param(
    [Parameter(Mandatory)][string]$Out,        # folder holding Moss-<version>-setup.exe and Moss-admin-control.exe
    [Parameter(Mandatory)][string]$Repo,       # repository root
    [Parameter(Mandatory)][string]$Evidence    # folder that receives logs and result.json
)
# Creates a throwaway standard user, then runs the package gate as that user: once with the real
# installer (must pass), once with the administrator-requiring control installer (must fail at the
# install step). Only this wrapper is elevated; the install and the uninstall are not.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'This account-creating proof is only for disposable Windows GitHub runners'
}
$setup = Get-ChildItem $Out -Filter 'Moss-*-setup.exe' | Select-Object -First 1
$control = Join-Path $Out 'Moss-admin-control.exe'
if (-not $setup -or -not (Test-Path $control)) { throw 'The installer or the control installer was not built' }
$gate = Join-Path $Repo 'rust-spike/shell/windows-packages/phase7_windows_package.py'
$buttons = Join-Path $Repo 'rust-spike/shell/tools/windows-buttons-inner.ps1'
$python = (Get-Command python.exe).Source
New-Item -ItemType Directory -Path $Evidence -Force | Out-Null

$work = 'C:\mossgate'
New-Item -ItemType Directory -Path $work -Force | Out-Null
$account = 'moss-pkg-proof'
$password = ConvertTo-SecureString ([guid]::NewGuid().ToString('N') + 'aA1!') -AsPlainText -Force
$user = New-LocalUser -Name $account -Password $password -AccountNeverExpires
$phaseError = $null
$cleanupFailed = $false
$process = $null
try {
    Add-LocalGroupMember -Group (Get-LocalGroup -SID 'S-1-5-32-545') -Member $user
    $sid = '*' + $user.SID.Value
    foreach ($path in @($work, $Evidence)) {
        & icacls $path /grant ($sid + ':(OI)(CI)M') /Q
        if ($LASTEXITCODE -ne 0) { throw "Could not grant the proof account access to $path" }
    }
    foreach ($path in @($Out, $Repo, (Split-Path $python -Parent))) {
        & icacls $path /grant ($sid + ':(OI)(CI)RX') /Q | Out-Null
    }
    $credential = [pscredential]::new("$env:COMPUTERNAME\$account", $password)
    # The installer unpacks into TEMP, so the account gets a folder it can write.
    $temp = Join-Path $work 'temp'
    New-Item -ItemType Directory -Path $temp -Force | Out-Null
    # The child process would otherwise inherit the runner account's profile variables.
    $home_dir = Join-Path $env:SystemDrive "Users\$account"
    $environment = @{ GITHUB_ACTIONS = 'true'; RUNNER_OS = 'Windows'; TEMP = $temp; TMP = $temp
        USERNAME = $account; USERPROFILE = $home_dir; HOMEDRIVE = $env:SystemDrive; HOMEPATH = "\Users\$account"
        APPDATA = "$home_dir\AppData\Roaming"; LOCALAPPDATA = "$home_dir\AppData\Local"
        # Windows asks this account for its password before the app makes the recovery key.
        MOSS_PROOF_PASSWORD = $credential.GetNetworkCredential().Password }
    foreach ($negative in @($false, $true)) {
        $suffix = if ($negative) { 'negative' } else { 'positive' }
        $installer = if ($negative) { $control } else { $setup.FullName }
        $evidence = Join-Path $Evidence $suffix
        New-Item -ItemType Directory -Path $evidence -Force | Out-Null
        $out = Join-Path $work "$suffix.out"; $err = Join-Path $work "$suffix.err"
        $arguments = '-I "{0}" --installer "{1}" --scratch "{2}" --evidence "{3}" --buttons "{4}"' -f $gate, $installer, (Join-Path $work $suffix), $evidence, $buttons
        Write-Host "COMMAND ($suffix): python $arguments"
        $process = Start-Process $python -Credential $credential -LoadUserProfile -WorkingDirectory $work -ArgumentList $arguments `
            -Environment $environment -RedirectStandardOutput $out -RedirectStandardError $err -PassThru
        if (-not $process.WaitForExit(2700000)) { & taskkill.exe /PID $process.Id /T /F | Out-Null; throw "$suffix gate exceeded forty-five minutes" }
        Get-Content $out -ErrorAction SilentlyContinue | Select-Object -Last 120
        Get-Content $err -ErrorAction SilentlyContinue | Select-Object -Last 40
        Write-Host "EXIT ($suffix): $($process.ExitCode)"
        $expected = if ($negative) { 1 } else { 0 }
        if ($process.ExitCode -ne $expected) { throw "Package $suffix gate gave exit $($process.ExitCode), expected $expected" }
        if ($negative -and -not (Select-String -Path $err -SimpleMatch 'install step failed')) {
            throw 'The administrator installer failed for some other reason than the install step'
        }
        if (-not $negative -and -not (Select-String -Path $out -SimpleMatch 'WINDOWS PACKAGE GATE PASSED')) {
            throw 'The gate exited cleanly without its pass line'
        }
    }
} catch {
    $phaseError = $_
} finally {
    if ($process -and -not $process.HasExited) { & taskkill.exe /PID $process.Id /T /F | Out-Null }
    Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$work\*" } | Stop-Process -Force -ErrorAction SilentlyContinue
    Copy-Item (Join-Path $work '*.out'), (Join-Path $work '*.err') $Evidence -ErrorAction SilentlyContinue
    try {
        $profile = Get-CimInstance Win32_UserProfile -Filter "SID='$($user.SID.Value)'"
        if ($profile -and -not $profile.Loaded) { $profile | Remove-CimInstance }
        Remove-LocalUser -Name $account
    } catch { $cleanupFailed = $true }
}
if ($phaseError -and $cleanupFailed) { throw "Package gate failed: $($phaseError.Exception.Message) Cleanup also failed" }
if ($cleanupFailed) { throw 'Could not confirm cleanup finished' }
if ($phaseError) { throw $phaseError }
Write-Host 'phase7_windows_package: real installer passed, administrator control failed at the install step as required'
