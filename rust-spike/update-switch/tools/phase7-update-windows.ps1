param([Parameter(Mandatory)][string]$Repo, [Parameter(Mandatory)][string]$Postgres)

# GitHub's Windows runner is elevated and the database refuses an administrator. Only this
# disposable wrapper is elevated; the runner and the negative controls run as a standard user.

$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') { throw 'Disposable Windows CI only' }
$work = Join-Path $env:RUNNER_TEMP 'update-standard-user'
New-Item -ItemType Directory $work | Out-Null
$account = 'moss-update-proof'

# Random logon password for the disposable account only. Never printed or written to disk.

$password = ConvertTo-SecureString ([guid]::NewGuid().ToString('N') + 'aA1!') -AsPlainText -Force
$user = New-LocalUser -Name $account -Password $password -AccountNeverExpires
try {
    Add-LocalGroupMember -Group (Get-LocalGroup -SID 'S-1-5-32-545') -Member $user

    # The controls rebuild patched binaries, so the account needs the toolchain and target too.
    # The workflow sets RUSTUP_HOME from bash, so rustup reports the native path.

    $rustupHome = (& rustup show home).Trim()
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $rustupHome)) { throw 'Could not resolve the rustup home' }
    $cargoHome = $env:CARGO_HOME
    if (-not $cargoHome) { throw 'Set a task-owned CARGO_HOME' }
    $cargoBin = Split-Path -Parent (Get-Command cargo.exe -ErrorAction Stop).Source
    New-Item -ItemType Directory -Force $env:CARGO_TARGET_DIR | Out-Null
    foreach ($path in @($work, $Repo, $Postgres, $env:CARGO_TARGET_DIR, $rustupHome, $cargoHome)) {
        & icacls $path /grant ('*' + $user.SID.Value + ':(OI)(CI)M') /Q
        if ($LASTEXITCODE -ne 0) { throw "Could not grant fixture access to $path" }
    }
    & icacls $cargoBin /grant ('*' + $user.SID.Value + ':(OI)(CI)RX') /Q
    if ($LASTEXITCODE -ne 0) { throw 'Could not grant fixture access to the Rust proxies' }
    $temp = Join-Path $work 'temp'
    New-Item -ItemType Directory $temp | Out-Null
    $credential = [pscredential]::new("$env:COMPUTERNAME\$account", $password)
    $python = (Get-Command python.exe).Source
    $tools = Join-Path $Repo 'rust-spike/update-switch/tools'

    # Start-Process -Credential inherits runneradmin's profile variables, and Windows resolves the
    # key store's known folder from them. Point them at the standard account's own profile.

    $launcher = Join-Path $work 'launch.ps1'
    @'
$ErrorActionPreference = 'Stop'
$sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$key = "Registry::HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid"
$env:USERPROFILE = [Environment]::ExpandEnvironmentVariables((Get-ItemPropertyValue -LiteralPath $key -Name ProfileImagePath))
$env:LOCALAPPDATA = Join-Path $env:USERPROFILE 'AppData\Local'
$env:APPDATA = Join-Path $env:USERPROFILE 'AppData\Roaming'
$env:HOMEDRIVE = [IO.Path]::GetPathRoot($env:USERPROFILE).TrimEnd('\')
$env:HOMEPATH = $env:USERPROFILE.Substring($env:HOMEDRIVE.Length)
# A credentialed process rebuilds PATH for its account; use the runner's existing toolchain.
$env:PATH = $env:MOSS_PROOF_PATH
& $env:MOSS_PROOF_PYTHON @args
exit $LASTEXITCODE
'@ | Set-Content -LiteralPath $launcher
    $steps = @(
        @{ name = 'runner'; args = @((Join-Path $tools 'phase7_update_switch.py'), '--postgres', $Postgres, '--scratch', (Join-Path $work 'proof')); expect = 'phase7_update_switch PASS' },
        @{ name = 'rollback'; args = @((Join-Path $tools 'phase7_update_rollback.py'), '--no-build', '--postgres', $Postgres, '--scratch', (Join-Path $work 'rollback')); expect = 'phase7_update_rollback PASS' },
        @{ name = 'controls'; args = @((Join-Path $tools 'negative_controls.py'), '--', '--postgres', $Postgres, '--scratch', (Join-Path $work 'negative')); expect = 'update switch negative controls PASS' },
        @{ name = 'rollback-controls'; args = @((Join-Path $tools 'rollback_negative_controls.py'), '--', '--postgres', $Postgres, '--scratch', (Join-Path $work 'rollback-negative')); expect = 'update rollback negative controls PASS' }
    )
    foreach ($step in $steps) {
        $out = Join-Path $work "$($step.name).out"
        $err = Join-Path $work "$($step.name).err"
        $quoted = @('-NoProfile', '-NonInteractive', '-File', ('"' + $launcher + '"')) + ($step.args | ForEach-Object { '"' + $_ + '"' })
        Write-Host "COMMAND: python $($step.args -join ' ')"
        $process = Start-Process -FilePath (Get-Process -Id $PID).Path -ArgumentList $quoted `
            -Credential $credential -LoadUserProfile -WorkingDirectory $Repo `
            -Environment @{ RUSTUP_HOME = $rustupHome; CARGO_HOME = $cargoHome; TEMP = $temp; TMP = $temp; MOSS_PROOF_PYTHON = $python; MOSS_PROOF_PATH = "$cargoBin;$env:PATH" } `
            -RedirectStandardOutput $out -RedirectStandardError $err -PassThru
        if (-not $process.WaitForExit(5400000)) { $process.Kill($true); throw "Update $($step.name) exceeded its deadline" }
        # Cleanup can print more than the tail holds, so the failure lines go first.
        Get-Content $out | Select-String -CaseSensitive -Pattern 'FAIL:|^AT: |^OS ERROR:|^INSTALL:' |
            Select-Object -Last 40 | ForEach-Object { $_.Line }
        Get-Content $out -Tail 80
        Get-Content $err -Tail 40
        Write-Host "EXIT: $($process.ExitCode)"
        if ($process.ExitCode -ne 0) { throw "Update $($step.name) failed" }
        if (-not (Select-String -Path $out -SimpleMatch $step.expect)) { throw "Update $($step.name) did not report a pass" }
    }
} finally {
    Remove-LocalUser -Name $account
}
