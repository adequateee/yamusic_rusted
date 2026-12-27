# Локальная проверка перед коммитом или релизом:
# 1) cargo clippy --workspace --all-targets -- -D warnings
# 2) cargo test --workspace
# 3) cargo clippy для Android Rust-моста (aarch64-linux-android)
# 4) Gradle testDebugUnitTest и lintDebug для Android-приложения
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
    if (-not $ndk) { throw 'Не найден NDK в ANDROID_HOME' }
    if (-not $env:JAVA_HOME) { $env:JAVA_HOME = 'E:\Android\android-studio\jbr' }

    $triple = 'aarch64-linux-android'
    $api = 29
    $llvm = "$ndk\toolchains\llvm\prebuilt\windows-x86_64"
    $clang = "$llvm\bin\$triple$api-clang.cmd"
    $env:CC_aarch64_linux_android = $clang
    $env:CXX_aarch64_linux_android = "$llvm\bin\$triple$api-clang++.cmd"
    $env:AR_aarch64_linux_android = "$llvm\bin\llvm-ar.exe"
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $clang
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS = '-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-as-needed -C link-arg=-lc++_shared -C link-arg=-Wl,--as-needed'
    $env:ANDROID_NDK_ROOT = $ndk
    $env:ANDROID_NDK = $ndk
    $env:ANDROID_NDK_HOME = $ndk
    if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = 'E:\Android\cargo-target\yamusic_rusted' }

    Write-Host '==> [3/4] Android Rust clippy (aarch64-linux-android)' -ForegroundColor Cyan
    & cargo clippy --release --target $triple --manifest-path "$root\android\rust\Cargo.toml" -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Android Rust clippy упал' }

    Write-Host '==> [4/4] Android Gradle testDebugUnitTest и lintDebug' -ForegroundColor Cyan
    Push-Location "$root\android"
    try {
        & .\gradlew.bat testDebugUnitTest lintDebug -PrustAbis=arm64-v8a -PrustProfile=fast --no-daemon
        if ($LASTEXITCODE -ne 0) { throw 'Android Gradle проверки упали' }
    } finally {
        Pop-Location
    }

    Write-Host '==> Все проверки пройдены.' -ForegroundColor Green
} finally {
    Pop-Location
}
