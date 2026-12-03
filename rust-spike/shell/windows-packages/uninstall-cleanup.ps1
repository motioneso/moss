param([Parameter(Mandatory)][string]$AppDir)
# Runs from the Moss uninstaller, as the person who installed it, with no elevation.
# Best effort: every step is allowed to fail so the uninstall itself always finishes.
# It touches only what points inside the install folder. Data folders are never read here.
$ErrorActionPreference = 'SilentlyContinue'
$prefix = $AppDir.TrimEnd('\') + '\'

# Logon tasks that start a Moss server from this install.
Get-ScheduledTask | Where-Object { $_.TaskName -like 'moss-server-*' } | ForEach-Object {
    # The launcher registers its own path in the extended form (\\?\C:\...), so compare without that prefix.
    $mine = @($_.Actions | Where-Object { $_.Execute -and $_.Execute.Replace('\\?\', '').StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) })
    if ($mine.Count -gt 0) { Unregister-ScheduledTask -TaskName $_.TaskName -Confirm:$false }
}

# Start-at-login entries the app wrote for this install.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$key = Get-Item $run
if ($key) {
    foreach ($name in $key.GetValueNames()) {
        if ($name -like 'Moss-*' -and ([string]$key.GetValue($name)).Replace('\\?\', '').IndexOf($prefix, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            Remove-ItemProperty -Path $run -Name $name
        }
    }
}

# Anything still running from the install folder holds files open and blocks removal.
Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -and $_.Id -ne $PID -and $_.ProcessName -notlike "unins*" -and $_.ProcessName -notlike "_iu*" } | Stop-Process -Force
Start-Sleep -Milliseconds 500
exit 0
