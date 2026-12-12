param(
    [Parameter(Mandatory)][string]$Work,
    [string]$Version = '7.0.0'
)
# Optional, disposable CI proof package. ci-build.ps1 has already built and uploaded release.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Fixture packages belong in disposable CI' }
foreach ($name in 'CARGO_TARGET_DIR', 'GITHUB_SHA', 'GITHUB_RUN_ID') {
    if (-not (Get-Item "env:$name" -ErrorAction SilentlyContinue)) { throw "$name must be set" }
}
$env:RUSTUP_TOOLCHAIN = '1.95.0'
$env:CARGO_BUILD_JOBS = '2'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$repo = (Get-Location).Path
$tools = Join-Path $repo 'rust-spike/shell/windows-packages'
function Native {
    & $args[0] @($args | Select-Object -Skip 1)
    if ($LASTEXITCODE -ne 0) { throw "Failed ($LASTEXITCODE): $($args -join ' ')" }
}
$hostInfo = & rustc -vV
if ($LASTEXITCODE -ne 0 -or $hostInfo -notcontains 'host: x86_64-pc-windows-msvc') {
    throw 'The fixture package requires the Windows x64 MSVC host'
}
$env:MOSS_COMPILED_BUNDLE = Join-Path $Work 'native-bundle/release/compiled_bundle.rs'
if ((Get-Item $env:MOSS_COMPILED_BUNDLE -ErrorAction Stop).Length -eq 0) {
    throw 'Reuse the same nonempty first-party bundle as release'
}
$release = Join-Path $Work "out/Moss-$Version-setup.exe"
$releaseBefore = (Get-FileHash -Algorithm SHA256 $release).Hash.ToLowerInvariant()
Push-Location (Join-Path $repo 'rust-spike/shell')
try {
    Native cargo build --locked --quiet -p moss-server --features fixture-web
    Native cargo build --locked --quiet -p moss-server --example seal-ai-credential -p moss-launcher --example instance-fixture
} finally { Pop-Location }
Native python (Join-Path $tools 'debug-package.py') --work $Work --version $Version
Copy-Item (Join-Path $env:CARGO_TARGET_DIR 'debug/examples/instance-fixture.exe') (Join-Path $Work 'debug-out')
Copy-Item (Join-Path $env:CARGO_TARGET_DIR 'debug/examples/seal-ai-credential.exe') (Join-Path $Work 'debug-out')
if ((Get-FileHash -Algorithm SHA256 $release).Hash.ToLowerInvariant() -ne $releaseBefore) {
    throw 'Debug build changed the release installer'
}
