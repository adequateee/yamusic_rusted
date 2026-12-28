# Автоматическое поднятие версии yamusic_rusted (Kitsune Edition):
# - обновляет Cargo.toml, crates/core/Cargo.toml, android/rust/Cargo.toml,
#   android/app/build.gradle.kts (versionCode + versionName),
#   packaging/aur/PKGBUILD, Cargo.lock и android/rust/Cargo.lock;
# - сверяет все манифесты по тем же правилам, что и CI;
# - прогоняет tools/check-all.ps1 (если не задан -SkipCheck);
# - создаёт коммит «Обновлена версия до X.Y.Z» и аннотированный тег vX.Y.Z.
#
# Примеры:
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\bump-version.ps1 1.1.9
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\bump-version.ps1 1.1.9 -DryRun
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string] $Version,
    [switch] $SkipCheck,
    [switch] $NoCommit,
    [switch] $NoTag,
    [switch] $DryRun
)

$ErrorActionPreference = 'Continue'
$PSDefaultParameterValues['*:ErrorAction'] = 'Stop'

# Допускаем передачу v1.1.9, но отсекаем опечатки вроде v.1.1.9.
if ($Version.StartsWith('v') -and -not $Version.StartsWith('v.')) {
    $Version = $Version.Substring(1)
}
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)$') {
    throw "Неверный формат версии '$Version'. Ожидается X.Y.Z (например, 1.1.9)."
}
$major = [int]$Matches[1]
$minor = [int]$Matches[2]
$patch = [int]$Matches[3]
if ($minor -ge 100 -or $patch -ge 100) {
    throw "MINOR и PATCH должны быть меньше 100 для схемы versionCode ($Version)."
}
$versionCode = $major * 10000 + $minor * 100 + $patch
$tagName = "v$Version"

$root = Split-Path -Parent $PSScriptRoot
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

function Read-Utf8([string]$Path) {
    [System.IO.File]::ReadAllText($Path, $utf8NoBom)
}

function Write-Utf8([string]$Path, [string]$Text) {
    [System.IO.File]::WriteAllText($Path, $Text, $utf8NoBom)
}

function Replace-Once([string]$Text, [string]$Pattern, [string]$Replacement, [string]$Label) {
    $re = [regex]::new($Pattern, [System.Text.RegularExpressions.RegexOptions]::Multiline)
    if (-not $re.IsMatch($Text)) {
        throw "Не найдено совпадение '$Label' (паттерн: $Pattern)"
    }
    return $re.Replace($Text, $Replacement, 1)
}

Push-Location $root
try {
    if (-not $DryRun -and -not $NoCommit) {
        $dirty = & git status --porcelain
        if ($LASTEXITCODE -ne 0) { throw 'git status упал' }
        if ($dirty) {
            throw "Рабочее дерево git не чистое. Закоммитьте или спрячьте изменения перед поднятием версии (или используйте -NoCommit)."
        }
    }

    if (-not $NoTag) {
        $existingTag = & git tag -l $tagName
        if ($existingTag) {
            throw "Локальный тег '$tagName' уже существует. Удалите его вручную или укажите другую версию."
        }
    }

    Write-Host "==> Поднятие версии до $Version (Android versionCode=$versionCode, тег=$tagName)" -ForegroundColor Cyan

    $files = @(
        'Cargo.toml',
        'crates/core/Cargo.toml',
        'android/rust/Cargo.toml',
        'android/app/build.gradle.kts',
        'packaging/aur/PKGBUILD',
        'Cargo.lock',
        'android/rust/Cargo.lock'
    )

    if ($DryRun) {
        Write-Host '==> DryRun: файлы не изменяются. Будут обновлены:' -ForegroundColor Yellow
        $files | ForEach-Object { Write-Host "  - $_" }
        exit 0
    }

    foreach ($toml in @('Cargo.toml', 'crates/core/Cargo.toml', 'android/rust/Cargo.toml')) {
        $p = Join-Path $root $toml
        $t = Read-Utf8 $p
        $t = Replace-Once $t '^version = "[^"]+"' "version = `"$Version`"" "$toml version"
        Write-Utf8 $p $t
    }

    $gradlePath = Join-Path $root 'android/app/build.gradle.kts'
    $g = Read-Utf8 $gradlePath
    $g = Replace-Once $g 'versionCode = \d+' "versionCode = $versionCode" 'build.gradle.kts versionCode'
    $g = Replace-Once $g 'versionName = "[^"]+"' "versionName = `"$Version`"" 'build.gradle.kts versionName'
    Write-Utf8 $gradlePath $g

    $pkgPath = Join-Path $root 'packaging/aur/PKGBUILD'
    $pkg = Read-Utf8 $pkgPath
    $pkg = Replace-Once $pkg '^pkgver=[^\r\n]+' "pkgver=$Version" 'PKGBUILD pkgver'
    Write-Utf8 $pkgPath $pkg

    $lockPath = Join-Path $root 'Cargo.lock'
    $lk = Read-Utf8 $lockPath
    foreach ($crate in @('yamusic-core', 'yamusic_rusted')) {
        $lk = Replace-Once $lk "(name = `"$crate`"\r?\nversion = )`"[^`"]+`"" "`${1}`"$Version`"" "Cargo.lock $crate"
    }
    Write-Utf8 $lockPath $lk

    $aLockPath = Join-Path $root 'android/rust/Cargo.lock'
    $alk = Read-Utf8 $aLockPath
    foreach ($crate in @('yamusic-core', 'yamusic_rusted_android')) {
        $alk = Replace-Once $alk "(name = `"$crate`"\r?\nversion = )`"[^`"]+`"" "`${1}`"$Version`"" "android/rust/Cargo.lock $crate"
    }
    Write-Utf8 $aLockPath $alk

    # Проверка манифестов, идентичная шагу в .github/workflows/build.yml.
    foreach ($toml in @('Cargo.toml', 'crates/core/Cargo.toml', 'android/rust/Cargo.toml')) {
        $v = (Select-String -Path (Join-Path $root $toml) -Pattern '^version = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
        if ($v -ne $Version) { throw "Проверка не прошла: в $toml версия '$v' != '$Version'" }
    }
    $av = (Select-String -Path $gradlePath -Pattern 'versionName = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    if ($av -ne $Version) { throw "Проверка не прошла: в android/app/build.gradle.kts версия '$av' != '$Version'" }

    Write-Host '==> Проверка Cargo.lock (--locked)' -ForegroundColor Cyan
    & cargo metadata --locked --format-version 1 > $null
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata --locked упал: Cargo.lock не синхронизирован' }

    if (-not $SkipCheck) {
        & (Join-Path $PSScriptRoot 'check-all.ps1')
        if ($LASTEXITCODE -ne 0) { throw 'check-all.ps1 упал' }
    }

    if (-not $NoCommit) {
        & git add -- @files
        if ($LASTEXITCODE -ne 0) { throw 'git add упал' }
        & git commit -m "Обновлена версия до $Version"
        if ($LASTEXITCODE -ne 0) { throw 'git commit упал' }
        if (-not $NoTag) {
            & git tag -a $tagName -m "$tagName (Kitsune)"
            if ($LASTEXITCODE -ne 0) { throw 'git tag упал' }
        }
    }

    Write-Host ''
    Write-Host "==> Готово: версия $Version подготовлена." -ForegroundColor Green
    if (-not $NoCommit) {
        Write-Host 'Дальше запушьте прицельно (НИКОГДА не используйте git push --tags):' -ForegroundColor Yellow
        Write-Host '  git push origin main'
        if (-not $NoTag) {
            Write-Host "  git push origin refs/tags/$tagName"
        }
        Write-Host 'После сборки релиза в CI не забудьте обновить sha256sums в packaging/aur/PKGBUILD.'
    }
} finally {
    Pop-Location
}
