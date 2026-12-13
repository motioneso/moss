param(
    [Parameter(Mandatory)][string]$Work,       # scratch folder for this build
    [string]$Version = '7.0.0'
)
# Disposable CI only: builds the real programs, the pinned PostgreSQL bundle, the pinned OpenSSL,
# stages them, and builds the unsigned per-user installer plus the administrator control installer.
# The Windows twin of macos-packages/ci-build.sh. Caches may pre-fill $Work\postgres and $Work\openssl.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This release build belongs in disposable CI' }
foreach ($name in 'CARGO_TARGET_DIR', 'RUNNER_TEMP') { if (-not (Get-Item "env:$name" -ErrorAction SilentlyContinue)) { throw "$name must be set" } }
$env:PYTHONDONTWRITEBYTECODE = '1'
$env:CARGO_BUILD_JOBS = '2'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
$env:RUSTUP_TOOLCHAIN = '1.95.0'
$repo = (Get-Location).Path
$shell = Join-Path $repo 'rust-spike/shell'
$target = $env:CARGO_TARGET_DIR
$dist = Join-Path $Work 'dist'
$web = Join-Path $dist 'web'
$pg = Join-Path $Work 'postgres'
$openssl = Join-Path $Work 'openssl'
$staged = Join-Path $Work 'staged'
$out = Join-Path $Work 'out'

function Native {
    & $args[0] @($args | Select-Object -Skip 1)
    if ($LASTEXITCODE -ne 0) { throw "Failed ($LASTEXITCODE): $($args -join ' ')" }
}
function Step($text) { Write-Host "== $text" }

foreach ($path in $dist, $web, $out) { New-Item -ItemType Directory -Path $path -Force | Out-Null }
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath
if (-not $vs) { throw 'Visual Studio build tools not found' }
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
# Microsoft's redistributable runtime for the toolset that builds everything here (the same folder
# VCToolsRedistDir names inside vcvars). It ships app-local, never installed on the machine.
$redistVersion = (Get-Content (Join-Path $vs 'VC\Auxiliary\Build\Microsoft.VCRedistVersion.default.txt') -ErrorAction Stop | Select-Object -First 1).Trim()
$crt = @(Get-ChildItem (Join-Path $vs "VC\Redist\MSVC\$redistVersion\x64") -Directory -Filter 'Microsoft.VC*.CRT' -ErrorAction Stop)
if ($crt.Count -ne 1 -or -not (Test-Path (Join-Path $crt[0].FullName 'vcruntime140.dll'))) { throw 'Expected one x64 Visual C++ runtime in the Visual Studio redistributable folder' }
$runtime = $crt[0].FullName

# Match the native build's offline first-party bundle. An ordinary developer server may
# omit it, but a fresh installed owner needs the required modules before opening Tasks.
Step 'offline first-party bundle'
if (-not $env:MOSS_COMPILED_BUNDLE) {
    $bundle = Join-Path $Work 'native-bundle'
    Native python (Join-Path $shell 'tools/build-native-bundle.py') $bundle
    $env:MOSS_COMPILED_BUNDLE = Join-Path $bundle 'release/compiled_bundle.rs'
}
if ((Get-Item $env:MOSS_COMPILED_BUNDLE -ErrorAction Stop).Length -eq 0) {
    throw 'The Windows release needs a nonempty compiled first-party bundle'
}

Step 'web build (wasm)'
Push-Location (Join-Path $repo 'rust-spike/ui/bindgen'); try { Native cargo build --locked --release --quiet } finally { Pop-Location }
Push-Location $shell
try {
    Native cargo build --locked --release --quiet -p moss-shell-ui --target wasm32-unknown-unknown
    Native (Join-Path $target 'release\ui-bindgen.exe') (Join-Path $target 'wasm32-unknown-unknown\release\moss-shell-ui.wasm') $web app
    Native python assets/build-assets.py $web
    Native python ../module-ui/build-assets.py (Join-Path $web 'module-shared')
    Copy-Item assets/index.html (Join-Path $web 'index.html')

    Step 'programs'
    # The programs import the shared Visual C++ runtime (the prebuilt ONNX runtime library needs it,
    # so it cannot be linked in). It ships beside them at staging; the import check below fails
    # the build if any program imports a runtime DLL that has no copy beside it.
    Native cargo build --locked --release --quiet -p moss-server -p moss-app -p moss-launcher
} finally { Pop-Location }
Native cargo build --locked --release --quiet --manifest-path (Join-Path $repo 'rust-spike/Cargo.toml') -p bundled-db --bin moss-db
Native cargo build --locked --release --quiet --manifest-path (Join-Path $repo 'rust-spike/update-switch/Cargo.toml') --bin moss-update
Native cargo build --locked --release --quiet --manifest-path (Join-Path $repo 'rust-spike/agents/Cargo.toml') --bin moss-runner --bin moss-tool-gateway
foreach ($name in 'moss-server', 'moss-app', 'moss-launcher', 'moss-db', 'moss-update', 'moss-runner', 'moss-tool-gateway') {
    Copy-Item (Join-Path $target "release\$name.exe") $dist
}

if (-not (Test-Path (Join-Path $pg 'bin\postgres.exe'))) {
    Step 'PostgreSQL bundle (pinned source build)'
    Native python -m pip install --require-hashes --only-binary=:all: -r (Join-Path $repo 'rust-spike/bundled-db/tools/requirements-ci.txt')
    Native C:\msys64\usr\bin\pacman.exe -S --noconfirm --needed bison flex
    $env:PATH += ';C:\msys64\usr\bin'
    $build = Join-Path $repo 'rust-spike/bundled-db/tools/build-pg-bundle.py'
    cmd /c "`"$vcvars`" && python `"$build`" --scratch `"$Work\pg-build`" --out `"$pg`""
    if ($LASTEXITCODE -ne 0) { throw 'Pinned database build failed' }
}
foreach ($file in 'bin\postgres.exe', 'lib\vector.dll', 'share\extension\vector.control') {
    if (-not (Test-Path (Join-Path $pg $file))) { throw "PostgreSQL bundle lacks $file" }
}

if (-not (Test-Path (Join-Path $openssl 'bin\openssl.exe'))) {
    Step 'OpenSSL (pinned source build)'
    # Strawberry Perl first: the Perl that ships with Git is too old or too unix-like for the build.
    if (Test-Path 'C:\Strawberry\perl\bin\perl.exe') { $env:PATH = 'C:\Strawberry\perl\bin;C:\Strawberry\c\bin;' + $env:PATH }
    $build = Join-Path $repo 'rust-spike/shell/windows-packages/build-openssl.py'
    cmd /c "`"$vcvars`" && python `"$build`" --scratch `"$Work\openssl-build`" --out `"$openssl`""
    if ($LASTEXITCODE -ne 0) { throw 'Pinned OpenSSL build failed' }
}

Step 'stage and package'
Native python (Join-Path $shell 'tools/stage-install.py') --dist $dist --postgres $pg --out $staged --windows --windows-openssl $openssl --windows-runtime $runtime
# Fails the build when a staged program imports a Visual C++ runtime DLL with no copy beside it.
Native python -I (Join-Path $shell 'windows-packages/runtime_imports.py') $staged
Native python (Join-Path $shell 'windows-packages/build.py') --staged $staged --version $Version --out $out
Get-ChildItem $out | ForEach-Object { Write-Host ("{0}  {1:N0} bytes" -f $_.Name, $_.Length) }
