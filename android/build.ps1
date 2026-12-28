# Обёртка над Gradle для сборки Android-клиента (Compose + Rust UniFFI):
#   .\build.ps1                      release APK для arm64-v8a
#   .\build.ps1 -Abi x86_64          для эмулятора
#   .\build.ps1 -Fast                с профилем Rust 'fast'
#   .\build.ps1 -DebugBuild          debug APK и профиль Rust 'debug'
#   .\build.ps1 -Install             и сразу поставить через adb
param(
    [ValidateSet('x86_64', 'arm64-v8a')] [string] $Abi = 'arm64-v8a',
    [switch] $Install,
    [switch] $DebugBuild,
    [switch] $Fast
)
# Не Stop: PowerShell 5.1 считает ошибкой любой вывод cargo/gradle в stderr.
# Внешние программы проверяются по $LASTEXITCODE, командлеты - через -ErrorAction Stop.
$ErrorActionPreference = 'Continue'
$PSDefaultParameterValues['*:ErrorAction'] = 'Stop'

$sdk = @(
    $env:ANDROID_HOME,
    $env:ANDROID_SDK_ROOT,
    [Environment]::GetEnvironmentVariable('ANDROID_HOME', 'User'),
    [Environment]::GetEnvironmentVariable('ANDROID_SDK_ROOT', 'User')
) | Where-Object { $_ } | Select-Object -First 1
if (-not $sdk) { throw 'ANDROID_HOME не задан' }
$env:ANDROID_HOME = $sdk

$javaHome = @(
    $env:JAVA_HOME,
    [Environment]::GetEnvironmentVariable('JAVA_HOME', 'User'),
    'E:\Android\android-studio\jbr'
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $javaHome) { throw 'JAVA_HOME не найден' }
$env:JAVA_HOME = $javaHome

foreach ($signingVar in @('ANDROID_KEYSTORE_PATH', 'ANDROID_KEYSTORE_PASSWORD', 'ANDROID_KEY_ALIAS', 'ANDROID_KEY_PASSWORD')) {
    $cur = [Environment]::GetEnvironmentVariable($signingVar, 'Process')
    if (-not $cur) {
        $usr = [Environment]::GetEnvironmentVariable($signingVar, 'User')
        if ($usr) {
            [Environment]::SetEnvironmentVariable($signingVar, $usr, 'Process')
        }
    }
}

$rustProfile = if ($Fast) { 'fast' } elseif ($DebugBuild) { 'debug' } else { 'release' }
$task = if ($DebugBuild) { 'assembleDebug' } else { 'assembleRelease' }
$variant = if ($DebugBuild) { 'debug' } else { 'release' }

Push-Location $PSScriptRoot
try {
    & .\gradlew.bat $task "-PrustAbis=$Abi" "-PrustProfile=$rustProfile"
    if ($LASTEXITCODE -ne 0) { throw "gradlew $task завершился с кодом $LASTEXITCODE" }
} finally {
    Pop-Location
}

$apkDir = Join-Path $PSScriptRoot "app\build\outputs\apk\$variant"
$apk = Get-ChildItem -Path $apkDir -Filter '*.apk' -File | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $apk) { throw "APK не найден в $apkDir" }
Write-Host ("APK: {0} ({1:N1} МБ)" -f $apk.FullName, ($apk.Length / 1MB))

if ($Install) {
    $adb = Join-Path $sdk 'platform-tools\adb.exe'
    if (-not (Test-Path $adb)) { throw "adb не найден: $adb" }
    & $adb install -r $apk.FullName
    if ($LASTEXITCODE -ne 0) { throw "adb install завершился с кодом $LASTEXITCODE" }
}
