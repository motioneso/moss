param(
    [string]$BuildReport = '.rust-locks/child-build.jsonl',
    [string]$Filter = 'windows_child',
    [string]$TestTarget = 'portability',
    [string]$ExpectedSummary = 'test result: ok\. 8 passed; 0 failed; 1 ignored',
    [string]$ExpectedFailurePattern = '',
    [switch]$ExpectFailure
)
# GitHub's Windows runner is elevated. Exercise the actual test binary as a separate standard
# local account; do not weaken the product's elevation refusal just to accommodate CI.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'This account-creating qualification script is only for disposable Windows GitHub runners'
}
$root = (Resolve-Path "$PSScriptRoot/../../..").Path
$state = Join-Path $root '.rust-locks'
$account = 'moss-child-proof'
$binary = Get-Content (Join-Path $root $BuildReport) | ForEach-Object {
    $entry = $_ | ConvertFrom-Json
    if ($entry.reason -eq 'compiler-artifact' -and $entry.target.name -eq $TestTarget -and $entry.executable) {
        $entry.executable
    }
} | Select-Object -Last 1
if (-not $binary) { throw 'No compiled test binary was reported by Cargo' }
# This random password is used only to create/log on the disposable CI account. Never print it
# or write it to disk. No project credential is involved.
$password = ConvertTo-SecureString ([guid]::NewGuid().ToString('N') + 'aA1!') -AsPlainText -Force
$user = New-LocalUser -Name $account -Password $password -AccountNeverExpires
$process = $null
try {
    Add-LocalGroupMember -Group (Get-LocalGroup -SID 'S-1-5-32-545') -Member $user
    # The standard account needs only this throwaway CI checkout and its temporary files.
    & icacls $root /grant ('*' + $user.SID.Value + ':(OI)(CI)M') /Q
    if ($LASTEXITCODE -ne 0) { throw 'Could not grant the proof account access to the checkout' }
    $temp = Join-Path $state 'standard-user-temp'
    New-Item -ItemType Directory -Path $temp -Force | Out-Null
    $credential = [pscredential]::new("$env:COMPUTERNAME\$account", $password)
    # Start-Process -Credential loads the account hive but otherwise inherits the caller's
    # user-profile environment. Expand known-folder registry values against the actual child's
    # profile, not runneradmin's. Keep this inside the standard-user process: no extra grants.
    $launcher = Join-Path $state 'windows-child-launch.ps1'
    @'
$ErrorActionPreference = 'Stop'
$sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$accountProfileKey = "Registry::HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid"
$accountProfilePath = Get-ItemPropertyValue -LiteralPath $accountProfileKey -Name ProfileImagePath
$env:USERPROFILE = [Environment]::ExpandEnvironmentVariables($accountProfilePath)
$env:LOCALAPPDATA = Join-Path $env:USERPROFILE 'AppData\Local'
$env:APPDATA = Join-Path $env:USERPROFILE 'AppData\Roaming'
$env:HOMEDRIVE = [IO.Path]::GetPathRoot($env:USERPROFILE).TrimEnd('\')
$env:HOMEPATH = $env:USERPROFILE.Substring($env:HOMEDRIVE.Length)
& $env:MOSS_PROOF_BINARY $env:MOSS_PROOF_FILTER '--nocapture' '--test-threads=1'
exit $LASTEXITCODE
'@ | Set-Content -LiteralPath $launcher
    $out = Join-Path $state 'windows-child.out'
    $err = Join-Path $state 'windows-child.err'
    # A launch error is not a test failure. Record resource facts without credentials so the
    # runner's disk error can be distinguished from accumulated profile/launch resources.
    Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' |
        Select-Object DeviceID, FreeSpace, Size | ConvertTo-Json -Compress | Write-Output
    try {
        $process = Start-Process -FilePath (Get-Process -Id $PID).Path `
            -ArgumentList @('-NoProfile', '-NonInteractive', '-File', ('"' + $launcher + '"')) `
            -Credential $credential -LoadUserProfile -WorkingDirectory $root `
            -Environment @{ TEMP = $temp; TMP = $temp; MOSS_PROOF_BINARY = $binary; MOSS_PROOF_FILTER = $Filter } `
            -RedirectStandardOutput $out -RedirectStandardError $err -PassThru
    } catch {
        $cause = $_.Exception.GetBaseException()
        Write-Output "Windows proof launch failed; native error code: $($cause.NativeErrorCode)"
        $profiles = @(Get-CimInstance Win32_UserProfile)
        Write-Output "Runner profiles: $($profiles.Count); loaded: $(@($profiles | Where-Object Loaded).Count)"
        throw
    }
    if (-not $process.WaitForExit(180000)) {
        $process.Kill($true)
        throw 'Windows child qualification exceeded three minutes'
    }
    Get-Content $out
    Get-Content $err
    if ($ExpectFailure) {
        if ($process.ExitCode -eq 0 -or -not (Select-String -Path $out -Pattern 'test result: FAILED. 0 passed; 1 failed')) {
            throw 'Negative control did not produce the expected test failure'
        }
        if ($ExpectedFailurePattern -and -not (Select-String -Path $out, $err -Pattern $ExpectedFailurePattern)) {
            throw 'Negative control failed outside its intended assertion'
        }
        Write-Output 'Negative control: expected failure observed.'
    } elseif ($process.ExitCode -ne 0 -or -not (Select-String -Path $out -Pattern $ExpectedSummary)) {
        throw "Windows child qualification failed or did not run the complete suite ($($process.ExitCode))"
    }
} finally {
    try {
        if ($process) {
            if (-not $process.HasExited) {
                $process.Kill($true)
                if (-not $process.WaitForExit(10000)) { throw 'Proof process did not exit during cleanup' }
            }
            $process.Dispose()
        }
        # Removing the account does not remove its loaded or on-disk profile. Every invocation
        # creates a new SID; reclaim only the profile belonging to this invocation's account.
        # The User Profile Service can unload the hive asynchronously after process exit.
        # Keep the cleanup assertion, but allow the service a bounded minute to finish.
        $profileDeadline = [DateTime]::UtcNow.AddSeconds(60)
        do {
            $profile = Get-CimInstance Win32_UserProfile -Filter "SID='$($user.SID.Value)'"
            if (-not $profile -or -not $profile.Loaded) { break }
            Start-Sleep -Milliseconds 250
        } while ([DateTime]::UtcNow -lt $profileDeadline)
        if ($profile) {
            if ($profile.Loaded) { throw 'Proof account profile remained loaded after process exit' }
            $profile | Remove-CimInstance
            if (Get-CimInstance Win32_UserProfile -Filter "SID='$($user.SID.Value)'") {
                throw 'Proof account profile survived cleanup'
            }
        }
        Write-Output 'Proof account profile cleanup verified.'
    } finally {
        & icacls $root /remove:g ('*' + $user.SID.Value) /Q
        Remove-LocalUser -Name $account
    }
}
