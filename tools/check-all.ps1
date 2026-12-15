# Локальная проверка перед коммитом или релизом:
# 1) cargo clippy --workspace --all-targets -- -D warnings
# 2) cargo test --workspace
# 3) cargo check/clippy для Android (aarch64-linux-android)
# 4) javac -Xlint:all для Android Java-сервисов
param(
    [switch] $SkipAndroid
)

$ErrorActionPreference = 'Continue'
$PSDefaultParameterValues['*:ErrorAction'] = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    Write-Host '==> [1/4] Desktop clippy' -ForegroundColor Cyan
    & cargo clippy --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Desktop clippy упал' }

    Write-Host '==> [2/4] Desktop tests' -ForegroundColor Cyan
    & cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw 'Desktop tests упали' }

    if ($SkipAndroid) {
        Write-Host '==> Android-проверки пропущены (-SkipAndroid)' -ForegroundColor Yellow
        exit 0
    }

    $sdk = @($env:ANDROID_HOME, [Environment]::GetEnvironmentVariable('ANDROID_HOME', 'User')) | Where-Object { $_ } | Select-Object -First 1
    if (-not $sdk) { throw 'ANDROID_HOME не задан (или запустите с -SkipAndroid)' }
    $env:ANDROID_HOME = $sdk
    $ndk = Get-ChildItem "$sdk\ndk" -Directory | Where-Object { $_.Name -match '^\d+(\.\d+){1,3}$' } | Sort-Object { [version]$_.Name } | Select-Object -Last 1 -ExpandProperty FullName
    $bt = Get-ChildItem "$sdk\build-tools" -Directory | Where-Object { $_.Name -match '^\d+(\.\d+){1,3}$' } | Sort-Object { [version]$_.Name } | Select-Object -Last 1 -ExpandProperty FullName
    $platform = Get-ChildItem "$sdk\platforms" -Directory | Where-Object { $_.Name -match '^android-\d+$' } | Sort-Object { [int]($_.Name -replace 'android-', '') } | Select-Object -Last 1 -ExpandProperty FullName
    if (-not $ndk -or -not $bt -or -not $platform) { throw 'Не найдены NDK, build-tools или platform в ANDROID_HOME' }
    if (-not $env:JAVA_HOME) { $env:JAVA_HOME = 'E:\Android\android-studio\jbr' }

    $triple = 'aarch64-linux-android'
    $api = 26
    $llvm = "$ndk\toolchains\llvm\prebuilt\windows-x86_64"
    $clang = "$llvm\bin\$triple$api-clang.cmd"
    $env:CC_aarch64_linux_android = $clang
    $env:CXX_aarch64_linux_android = "$llvm\bin\$triple$api-clang++.cmd"
    $env:AR_aarch64_linux_android = "$llvm\bin\llvm-ar.exe"
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $clang
    $env:ANDROID_NDK_ROOT = $ndk
    $env:ANDROID_NDK = $ndk
    $env:ANDROID_NDK_HOME = $ndk
    if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = 'E:\Android\cargo-target\yamusic_rusted' }

    Write-Host '==> [3/4] Android clippy (aarch64-linux-android)' -ForegroundColor Cyan
    & cargo clippy --release --target $triple --manifest-path "$root\android\Cargo.toml" -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Android clippy упал' }

    Write-Host '==> [4/4] Android javac (-Xlint:all)' -ForegroundColor Cyan
    $out = Join-Path $env:CARGO_TARGET_DIR 'javac-check'
    Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force "$out\classes", "$out\gen" | Out-Null
    try {
        Copy-Item "$root\android\res" "$out\res" -Recurse
        Copy-Item "$root\android\java" "$out\java" -Recurse
        Copy-Item "$root\android\AndroidManifest.xml" "$out\AndroidManifest.xml" -Force
        & "$bt\aapt2.exe" compile --dir "$out\res" -o "$out\res.zip"
        if ($LASTEXITCODE -ne 0) { throw 'aapt2 compile упал' }
        & "$bt\aapt2.exe" link -o "$out\u.apk" --manifest "$out\AndroidManifest.xml" -I "$platform\android.jar" --java "$out\gen" "$out\res.zip"
        if ($LASTEXITCODE -ne 0) { throw 'aapt2 link упал' }
        $sources = Get-ChildItem "$out\java", "$out\gen" -Recurse -Filter *.java | ForEach-Object FullName
        & "$env:JAVA_HOME\bin\javac.exe" --release 11 -Xlint:all -encoding UTF-8 -classpath "$platform\android.jar" -d "$out\classes" @sources
        if ($LASTEXITCODE -ne 0) { throw 'javac упал' }
    } finally {
        Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
    }

    Write-Host '==> Все проверки пройдены.' -ForegroundColor Green
} finally {
    Pop-Location
}
