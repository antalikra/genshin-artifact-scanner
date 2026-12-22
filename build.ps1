# Builds the APK. Needs JAVA_HOME (JDK 17), ANDROID_HOME with an NDK, Gradle 8.9 and Rust stable.
# -Emulator also builds for x86_64, to run in an emulator on a PC.
param([switch]$Emulator)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$ndk = Get-ChildItem "$env:ANDROID_HOME/ndk" | Sort-Object { [version]$_.Name } | Select-Object -Last 1
$bin = "$ndk/toolchains/llvm/prebuilt/windows-x86_64/bin"
$libs = "$PSScriptRoot/android/app/src/main/jniLibs"
$target = $env:CARGO_TARGET_DIR ?? "$PSScriptRoot/target"

$abis = [ordered]@{ 'aarch64-linux-android' = 'arm64-v8a' }
if ($Emulator) { $abis['x86_64-linux-android'] = 'x86_64' }

if (Test-Path $libs) { Remove-Item -Recurse -Force $libs }
$cargoHome = $env:CARGO_HOME ?? "$HOME/.cargo"
$env:CARGO_ENCODED_RUSTFLAGS = @(
    # Android 15+ devices may use 16 KB memory pages.
    '-Clink-arg=-Wl,-z,max-page-size=16384'
    # Keep this PC's folder names out of the binary.
    "--remap-path-prefix=$((Resolve-Path $cargoHome).Path)=cargo"
    "--remap-path-prefix=$PSScriptRoot=."
    "--remap-path-prefix=$([IO.Path]::GetFullPath($target))=target"
) -join [char]0x1f

Push-Location $PSScriptRoot
try {
    foreach ($triple in $abis.Keys) {
        $name = $triple.ToUpper().Replace('-', '_')
        Set-Item "env:CARGO_TARGET_${name}_LINKER" "$bin/${triple}29-clang.cmd"
        rustup target add --toolchain stable $triple
        cargo +stable build --release -p scanner-core --target $triple
        New-Item -ItemType Directory -Force "$libs/$($abis[$triple])" | Out-Null
        Copy-Item "$target/$triple/release/libscanner_core.so" "$libs/$($abis[$triple])/"
    }
    gradle -p android assembleRelease --console=plain
} finally {
    Pop-Location
}

$output = if ($env:SCANNER_BUILD_DIR) { "$env:SCANNER_BUILD_DIR/app" } else { "$PSScriptRoot/android/app/build" }
Copy-Item "$output/outputs/apk/release/app-release.apk" "$PSScriptRoot/artifact-scanner.apk"
Write-Host "Done: $PSScriptRoot/artifact-scanner.apk"
