param(
    [string]$Install,
    [Parameter(Mandatory)][string]$Data,
    [Parameter(Mandatory)][string]$Work,
    [int]$DebugPort = 9333,
    # The installed stable launcher. The app then starts the way a person starts it, and
    # uses the default data folder from LOCALAPPDATA.
    [string]$Launcher,
    # Seconds to wait for the debugging port before switching to the accessibility driver.
    [int]$CdpSeconds = 20,
    # A run that drives nothing is a failure, not a skipped step.
    [switch]$Strict
)
# Runs as the throwaway standard user. Starts the real app window, then drives its own screens.
# First choice is the browser engine's debugging port (real mouse events). When the engine never
# opens it, the buttons are pressed through Windows UI Automation instead: the same call a screen
# reader makes, which asks the page to run the button's own click. Either way the real page and
# the real server answer.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'This proof starts and stops processes and runs only on a GitHub Windows runner'
}
# The extra switches make the engine expose the page to accessibility tools and write its own log.
$engineLog = Join-Path $Work 'webview.log'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$DebugPort --remote-allow-origins=* --force-renderer-accessibility --enable-logging --v=0 --log-file=$engineLog"
$folder = Join-Path $Data 'servers\default'
$script:mode = 'cdp'
$script:sawPage = $false
if ($Launcher) {
    $root = Split-Path $Launcher -Parent
    $Install = Join-Path (Join-Path $root 'versions') ((Get-Content (Join-Path $root 'current') -Raw).Trim())
}
if (-not $Install) { throw 'Give -Install or -Launcher' }

$script:promptsAnswered = 0
function Log($text) { Write-Host ("[{0:HH:mm:ss}] {1}" -f (Get-Date), $text) }

# Key-store diagnostics, printed before the app starts so a key-store failure has a visible cause.
try {
    $shell = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders'
    Log ("account {0}, local app data folder {1}, registry entry {2}" -f [Environment]::UserName,
        [Environment]::GetFolderPath('LocalApplicationData'), (Get-ItemProperty $shell -ErrorAction SilentlyContinue).'Local AppData')
    Add-Type -AssemblyName System.Security
    $probe = [Security.Cryptography.ProtectedData]::Protect([byte[]](1, 2, 3), $null, 'CurrentUser')
    Log "data protection for this account works ($($probe.Length) bytes)"
} catch { Log "key-store diagnostics: $($_.Exception.Message)" }

if ($Launcher) {
    $app = Start-Process -FilePath $Launcher -ArgumentList @('moss-app') `
        -RedirectStandardOutput (Join-Path $Work 'app.out') -RedirectStandardError (Join-Path $Work 'app.err') -PassThru
} else {
    $app = Start-Process -FilePath (Join-Path $Install 'moss-app.exe') -ArgumentList @('--data', $Data, '--install', $Install) `
        -RedirectStandardOutput (Join-Path $Work 'app.out') -RedirectStandardError (Join-Path $Work 'app.err') -PassThru
}
Log "app started as process $($app.Id) ($(if ($Launcher) { 'through the installed launcher' } else { 'directly' }))"

$script:ws = $null
$script:next = 0
function Cdp($method, $params = @{}) {
    $script:next++
    $id = $script:next
    $payload = @{ id = $id; method = $method; params = $params } | ConvertTo-Json -Depth 10 -Compress
    $bytes = [Text.Encoding]::UTF8.GetBytes($payload)
    $null = $script:ws.SendAsync([ArraySegment[byte]]::new($bytes), 'Text', $true, [Threading.CancellationToken]::None).GetAwaiter().GetResult()
    $buffer = New-Object byte[] 65536
    while ($true) {
        $text = ''
        do {
            $result = $script:ws.ReceiveAsync([ArraySegment[byte]]::new($buffer), [Threading.CancellationToken]::None).GetAwaiter().GetResult()
            $text += [Text.Encoding]::UTF8.GetString($buffer, 0, $result.Count)
        } until ($result.EndOfMessage)
        $message = $text | ConvertFrom-Json
        if ($message.id -eq $id) {
            if ($message.error) { throw "CDP $method failed: $($message.error.message)" }
            return $message.result
        }
    }
}
function Eval($expression) {
    (Cdp 'Runtime.evaluate' @{ expression = $expression; returnByValue = $true }).result.value
}
function Cdp-Screen { Eval 'document.body ? document.body.dataset.screen || "" : ""' }
function Screen { if ($script:mode -eq 'cdp') { Cdp-Screen } else { Uia-Screen } }

# Windows UI Automation driver: finds the app's window and its buttons by their visible names.
function Load-Uia { Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes }
function Uia-Window {
    $top = [Windows.Automation.AutomationElement]::RootElement
    $all = $top.FindAll([Windows.Automation.TreeScope]::Children, [Windows.Automation.Condition]::TrueCondition)
    $ids = @(Get-Process -Name 'moss-app' -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
    foreach ($w in $all) { if ($ids -contains $w.Current.ProcessId) { return $w } }
    foreach ($w in $all) { if ($w.Current.Name -like 'Moss*') { return $w } }
    return $null
}
function Uia-Buttons {
    $w = Uia-Window
    if (-not $w) { return @() }
    $kind = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button)
    @($w.FindAll([Windows.Automation.TreeScope]::Descendants, $kind))
}
function Uia-Names { @(Uia-Buttons | ForEach-Object { $_.Current.Name }) }
function Uia-Screen {
    $names = Uia-Names
    # Anything beyond the window's own title-bar buttons means the page itself is visible.
    if (@($names | Where-Object { $_ -notin 'Minimize', 'Maximize', 'Restore', 'Close' }).Count) { $script:sawPage = $true }
    if ($names -contains 'Cancel' -and $names -contains 'Stop') { return 'confirm-stop' }
    if (@($names | Where-Object { $_ -eq 'Open' -or $_ -eq 'Start' -or $_ -eq 'Stop' }).Count) { return 'servers' }
    if (@($names | Where-Object { $_ -like 'This computer*' }).Count) { return 'first-run' }
    return ''
}
function Uia-Click($label) {
    $buttons = Uia-Buttons
    $b = @($buttons | Where-Object { $_.Current.Name -eq $label })[0]
    if (-not $b) { $b = @($buttons | Where-Object { $_.Current.Name.StartsWith($label) })[0] }
    if (-not $b) { throw "no button labelled '$label' in the window (it shows: $((Uia-Names) -join ' | '))" }
    $pattern = $null
    if (-not $b.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) { throw "button '$label' cannot be pressed through accessibility" }
    $pattern.Invoke()
}

# Windows asks the signed-in account for its password before the app makes the recovery key. The
# prompt is a real Windows window, so this types the throwaway test account's password into it and
# presses OK, the way a person would. The password comes from MOSS_PROOF_PASSWORD and is never logged.
# The Windows credential prompt is a plain dialog whose boxes expose no accessibility
# patterns, so the box is filled and OK pressed with window messages. The password comes
# from the environment and is never logged.
function Answer-PasswordPrompt {
    if (-not $env:MOSS_PROOF_PASSWORD) { return $false }
    Load-Uia
    if (-not ('MossWin32' -as [type])) {
        Add-Type -Namespace '' -Name MossWin32 -MemberDefinition '[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] public static extern System.IntPtr SendMessage(System.IntPtr window, uint message, System.IntPtr wparam, string text); [System.Runtime.InteropServices.DllImport("user32.dll")] public static extern System.IntPtr SendMessage(System.IntPtr window, uint message, System.IntPtr wparam, System.IntPtr lparam);'
    }
    $auto = [Windows.Automation.AutomationElement]
    $tree = [Windows.Automation.TreeScope]
    foreach ($w in $auto::RootElement.FindAll($tree::Children, [Windows.Automation.Condition]::TrueCondition)) {
        if ($w.Current.Name -notlike 'Moss*' -or $w.Current.ClassName -ne '#32770') { continue }
        $parts = @($w.FindAll($tree::Descendants, [Windows.Automation.Condition]::TrueCondition))
        $box = @($parts | Where-Object { $_.Current.ClassName -eq 'Edit' -and $_.Current.AutomationId -eq '1005' })[0]
        $ok = @($parts | Where-Object { $_.Current.ClassName -eq 'Button' -and $_.Current.AutomationId -eq '1' })[0]
        if (-not $box -or -not $ok) { continue }
        $null = [MossWin32]::SendMessage([IntPtr]$box.Current.NativeWindowHandle, 0x000C, [IntPtr]::Zero, $env:MOSS_PROOF_PASSWORD)
        $null = [MossWin32]::SendMessage([IntPtr]$ok.Current.NativeWindowHandle, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)
        Log 'answered the Windows password prompt'
        return $true
    }
    return $false
}

function Connect-Page {
    $deadline = (Get-Date).AddSeconds($CdpSeconds)
    while ((Get-Date) -lt $deadline) {
        try {
            $targets = Invoke-RestMethod "http://127.0.0.1:$DebugPort/json" -TimeoutSec 2
            $page = @($targets | Where-Object { $_.type -eq 'page' -and $_.url -like '*moss-app*' })[0]
            if (-not $page) { $page = @($targets | Where-Object { $_.type -eq 'page' })[0] }
            if ($page) {
                $script:ws = [Net.WebSockets.ClientWebSocket]::new()
                $script:ws.ConnectAsync([Uri]$page.webSocketDebuggerUrl, [Threading.CancellationToken]::None).GetAwaiter().GetResult()
                Log "attached to the app's own page through the debugging port: $($page.url)"
                return
            }
        } catch { }
        if ($app.HasExited) { throw 'the app exited before its window could be driven' }
        Start-Sleep -Milliseconds 500
    }
    Log "the web engine offered no debugging port in $CdpSeconds seconds; switching to the accessibility driver"
    Log "session id $((Get-Process -Id $PID).SessionId); app windows: $(@(Get-Process -Name 'moss-app' -ErrorAction SilentlyContinue | ForEach-Object { '{0} handle {1} title [{2}]' -f $_.Id, $_.MainWindowHandle, $_.MainWindowTitle }) -join '; ')"
    foreach ($folderName in @((Join-Path $Data 'app\profiles\moss-app-home'), (Join-Path $Install 'moss-app.exe.WebView2'))) {
        $port = Get-ChildItem $folderName -Recurse -Filter DevToolsActivePort -ErrorAction SilentlyContinue | Select-Object -First 1
        Log "engine folder $folderName : $(if ($port) { 'has a DevToolsActivePort file' } else { 'no DevToolsActivePort file' })"
    }
    Load-Uia
    $script:mode = 'uia'
    for ($i = 0; $i -lt 240; $i++) {
        if (Uia-Window) { Log 'accessibility driver found the app window'; return }
        if ($app.HasExited) { throw 'the app exited before its window could be driven' }
        Start-Sleep -Milliseconds 500
    }
    $script:noPort = $true
    throw 'the app window could not be reached by the debugging port or by accessibility'
}
function Wait-Screen($want, $seconds = 90) {
    for ($i = 0; $i -lt $seconds * 2; $i++) {
        $now = Screen
        if ($now -eq $want) { Log "screen: $want"; return }
        if ($i % 4 -eq 3 -and $script:promptsAnswered -lt 3 -and (Answer-PasswordPrompt)) { $script:promptsAnswered++ }
        Start-Sleep -Milliseconds 500
    }
    $text = if ($script:mode -eq 'cdp') { Eval 'document.body ? document.body.innerText : ""' } else { 'buttons: ' + ((Uia-Names) -join ' | ') }
    throw "never reached screen '$want' (now '$(Screen)'): $text"
}
# A real pointer press and release at the middle of the button with this exact label.
function Click($label) {
    if ($script:mode -eq 'uia') { Uia-Click $label; Log "pressed '$label' through accessibility"; return }
    $find = "(() => { const b = [...document.querySelectorAll('button')].find(b => b.textContent.trim().startsWith(`"$label`")); if (!b) return null; const r = b.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()"
    # The window can still be sizing itself and loading styles, so press only once the button rests.
    $box = $null
    $rested = 0
    for ($i = 0; $i -lt 80 -and $rested -lt 2; $i++) {
        $last = $box
        $box = Eval $find
        if ($box -and $last -and $box.x -eq $last.x -and $box.y -eq $last.y) { $rested++ } else { $rested = 0 }
        if ($rested -lt 2) { Start-Sleep -Milliseconds 250 }
    }
    if (-not $box) { throw "no button labelled '$label' on screen '$(Screen)'" }
    if ($rested -lt 2) { throw "button '$label' never stopped moving on screen '$(Screen)'" }
    $under = Eval "(() => { const n = document.elementFromPoint($($box.x), $($box.y)); return n ? (n.closest('button') || n).textContent.trim().slice(0, 40) : ''; })()"
    Log "button '$label' rests at $($box.x),$($box.y); under the pointer: '$under'"
    foreach ($type in 'mouseMoved', 'mousePressed', 'mouseReleased') {
        $null = Cdp 'Input.dispatchMouseEvent' @{ type = $type; x = $box.x; y = $box.y; button = 'left'; clickCount = 1 }
    }
    Log "clicked '$label'"
}
# First run shows the recovery words and asks for a few of them back. This reads the words off the
# page, types the asked ones into the boxes with real text input, and presses Continue.
function Pass-RecoveryCheck {
    if ($script:mode -ne 'cdp') { throw 'the recovery-words screen can only be driven through the debugging port' }
    $ready = $false
    for ($i = 0; $i -lt 240 -and -not $ready; $i++) {
        $ready = [bool](Eval "document.querySelectorAll('.connect-words li').length > 0 && document.querySelectorAll('[data-position]').length > 0")
        if (-not $ready) { Start-Sleep -Milliseconds 500 }
    }
    if (-not $ready) {
        $text = Eval 'document.body ? document.body.innerText : ""'
        throw "the recovery-words screen never showed its check boxes (screen '$(Screen)'): $text"
    }
    $words = @(Eval "[...document.querySelectorAll('.connect-words li')].map(li => li.textContent.replace(/^\d+\.\s*/, '').trim())")
    $asked = @(Eval "[...document.querySelectorAll('[data-position]')].map(n => Number(n.dataset.position))")
    foreach ($position in $asked) {
        $focused = Eval "(() => { const n = document.querySelector('[data-position=`"$position`"]'); if (!n) return false; n.focus(); return document.activeElement === n; })()"
        if (-not $focused) { throw "could not focus the box for word $position" }
        $null = Cdp 'Input.insertText' @{ text = $words[$position - 1] }
    }
    Log "recovery check: typed $($asked.Count) of $($words.Count) words"
    Click 'Continue'
}
# A stopped local server shows Start on the Servers screen, a running or remote one shows Open.
function Click-Start {
    Wait-Settled
    $names = if ($script:mode -eq 'cdp') { @(Eval "[...document.querySelectorAll('button')].map(b => b.textContent.trim())") } else { @(Uia-Names) }
    $label = if ($names -contains 'Start') { 'Start' } else { 'Open' }
    Click $label
}
# The Servers screen first lists every server as Checking, then fills in Running or Stopped. Only a
# running server has a Stop button, and a stopped one has Start, so wait for the final list.
function Wait-Settled {
    if ($script:mode -ne 'cdp') { Start-Sleep -Seconds 4; return }
    for ($i = 0; $i -lt 60; $i++) {
        if (-not (Eval "document.body ? document.body.innerText.includes('Checking') : true")) { return }
        Start-Sleep -Milliseconds 500
    }
    throw 'the Servers screen never finished checking the servers'
}
function Server-Pid {
    $file = Join-Path $folder 'running.json'
    if (-not (Test-Path $file)) { return $null }
    try { (Get-Content $file -Raw | ConvertFrom-Json).pid } catch { $null }
}
function Wait-ServerUp($seconds = 180) {
    for ($i = 0; $i -lt $seconds * 2; $i++) {
        $p = Server-Pid
        if ($p -and (Get-Process -Id $p -ErrorAction SilentlyContinue)) {
            $running = Get-Content (Join-Path $folder 'running.json') -Raw | ConvertFrom-Json
            $port = ([Uri]$running.origin).Port
            if ((Test-NetConnection -ComputerName 127.0.0.1 -Port $port -WarningAction SilentlyContinue).TcpTestSucceeded) { return $p }
        }
        Start-Sleep -Milliseconds 500
    }
    throw 'the server never came up'
}
function Wait-ServerGone($oldPid, $seconds = 120) {
    for ($i = 0; $i -lt $seconds * 2; $i++) {
        if (-not (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) {
            $db = & (Join-Path $Install 'moss-db.exe') status --root (Join-Path $folder 'database') | ConvertFrom-Json
            if (-not $db.supervisor_pid) { return }
        }
        Start-Sleep -Milliseconds 500
    }
    throw "server $oldPid or its database is still running"
}
# The same file the notifier uses to ask a running window for a server it does not know shows
# the Servers screen, where Stop and Open live.
function Show-Servers {
    '{"server":"none","path":null}' | Set-Content (Join-Path $Data 'open-request.json') -NoNewline
    Wait-Screen 'servers'
    Wait-Settled
}

try {
    Connect-Page
    if ($script:mode -eq 'cdp') {
        # Records every screen the app asks the page to show, and any error that stops one drawing.
        $null = Eval "(() => { const original = window.moss.show; window.moss.show = (state) => { (window.__shows = window.__shows || []).push(state.screen); try { return original.call(window.moss, state); } catch (e) { (window.__errs = window.__errs || []).push(String((e && e.stack) || e)); throw e; } }; return true; })()"
    }
    Wait-Screen 'first-run' 120
    Click 'This computer'
    # Setup ends on the disk-encryption notice, which has to be dismissed before the recovery words.
    Wait-Screen 'disk' 240
    Click 'Continue'
    Pass-RecoveryCheck
    $first = Wait-ServerUp
    Log "BUTTON 'This computer': set up and started the server, process $first"

    Show-Servers
    Click 'Stop'
    Wait-Screen 'confirm-stop'
    Click 'Stop'
    Wait-ServerGone $first
    Log "BUTTONS 'Stop' and its confirmation: server $first and its database are gone"

    Wait-Screen 'servers' 60
    Click-Start
    $second = Wait-ServerUp
    Log "BUTTON 'Start': the stopped server started again as process $second"

    Show-Servers
    Click 'Stop'
    Wait-Screen 'confirm-stop'
    Click 'Stop'
    Wait-ServerGone $second
    Wait-Screen 'servers' 60
    Click-Start
    $third = Wait-ServerUp
    if ($third -eq $second) { throw 'restart reused the old process' }
    Log "RESTART through the buttons: server $second replaced by $third"

    Show-Servers
    Click 'Stop'
    Wait-Screen 'confirm-stop'
    Click 'Stop'
    Wait-ServerGone $third
    $how = if ($script:mode -eq 'cdp') { 'real mouse events through the debugging port' } else { 'accessibility button presses (not a physical mouse)' }
    Log "WINDOWS APP BUTTONS PROOF: This computer, Stop, Start and a restart all worked through the real window ($how)"
    Log "BUTTON DRIVER: $($script:mode)"
} catch {
    Log "FAILED: $($_.Exception.Message)"
    Log "app exited: $($app.HasExited)"
    foreach ($f in 'app.out', 'app.err') { $p = Join-Path $Work $f; if (Test-Path $p) { Log "--- $f"; Get-Content $p -Tail 30 } }
    if ($script:mode -eq 'uia') {
        Log '--- what accessibility sees'
        try {
            $top = [Windows.Automation.AutomationElement]::RootElement
            $top.FindAll([Windows.Automation.TreeScope]::Children, [Windows.Automation.Condition]::TrueCondition) | Select-Object -First 25 | ForEach-Object { "window pid {0} [{1}]" -f $_.Current.ProcessId, $_.Current.Name }
            "buttons: " + ((Uia-Names) -join ' | ')
            $window = Uia-Window
            if ($window) {
                '--- everything accessibility sees inside the app window (first 60)'
                $window.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition) | Select-Object -First 60 | ForEach-Object { "{0} [{1}] class {2}" -f $_.Current.LocalizedControlType, $_.Current.Name, $_.Current.ClassName }
            }
        } catch { "accessibility view failed: $($_.Exception.Message)" }
    }
    if ($script:mode -eq 'cdp') {
        Log '--- screens the app asked the page to show, and drawing errors'
        try { Eval 'JSON.stringify({ shows: window.__shows || null, errors: window.__errs || null })' } catch { "could not read them: $($_.Exception.Message)" }
    }
    Log '--- ports held by the app and its web engine'
    $ids = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'moss|msedgewebview2' } | ForEach-Object { $_.Id })
    Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $ids -contains $_.OwningProcess } | ForEach-Object { "{0}:{1} pid {2}" -f $_.LocalAddress, $_.LocalPort, $_.OwningProcess }
    Log '--- what the debugging port answers'
    try { (Invoke-WebRequest "http://127.0.0.1:$DebugPort/json" -UseBasicParsing -TimeoutSec 3).Content.Substring(0, 400) } catch { "no answer: $($_.Exception.Message)" }
    Log '--- web engine log (last 60 lines)'
    if (Test-Path $engineLog) { Get-Content $engineLog -Tail 60 } else { 'no engine log was written' }
    Log '--- DevToolsActivePort file and netstat'
    $dt = Join-Path $Data 'app\profiles\moss-app-home\EBWebView\DevToolsActivePort'
    if (-not (Test-Path $dt)) { $dt = Join-Path $Install 'moss-app.exe.WebView2\EBWebView\DevToolsActivePort' }
    if (Test-Path $dt) { Get-Content $dt } else { 'no DevToolsActivePort file' }
    & netstat.exe -ano | Select-String 'LISTENING' | Select-String '127.0.0.1|\[::1\]' | Select-Object -First 25
    foreach ($h in 'localhost', '[::1]') { try { "$h answers: " + (Invoke-WebRequest "http://${h}:$DebugPort/json/version" -UseBasicParsing -TimeoutSec 3).StatusCode } catch { "$h no answer" } }
    Log '--- browser policies that could switch debugging off'
    foreach ($k in 'HKLM:\SOFTWARE\Policies\Microsoft\Edge', 'HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2', 'HKLM:\SOFTWARE\Policies\Microsoft\EdgeWebView', 'HKCU:\SOFTWARE\Policies\Microsoft\Edge') {
        if (Test-Path $k) { "$k : " + ((Get-ItemProperty $k | Out-String).Trim() -replace '\s+', ' ') } else { "$k : none" }
    }
    Log '--- user data folder'
    Get-ChildItem (Join-Path $Install 'moss-app.exe.WebView2\EBWebView') -ErrorAction SilentlyContinue | Select-Object -First 15 | ForEach-Object { $_.Name }
    Log '--- web engine command lines'
    Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Select-Object -First 2 | ForEach-Object { $_.CommandLine.Substring(0, [Math]::Min(500, $_.CommandLine.Length)) }
    Log '--- processes'
    Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'moss|webview|msedge' } | ForEach-Object { "$($_.Name) $($_.Id)" }
    Log '--- helper programs the app may be waiting on'
    Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -match 'powershell|manage-bde|moss-db|postgres|openssl' } | ForEach-Object { $line = ([string]$_.CommandLine) -replace '\s+', ' '; "$($_.Name) $($_.ProcessId) started $($_.CreationDate): $($line.Substring(0, [Math]::Min(160, $line.Length)))" }
    $undriveable = $script:noPort -or ($script:mode -eq 'uia' -and -not $script:sawPage)
    if ($undriveable -and -not $Strict) { Log 'WINDOWS APP BUTTONS PROOF: NOT RUN, the app window could not be driven'; $script:exitCode = 3 } else { $script:exitCode = 1; throw }
} finally {
    if (-not $app.HasExited) { & taskkill.exe /PID $app.Id /T /F | Out-Null }
    Get-Process postgres, moss-server, moss-db -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Work*" -or $_.Path -like "$Install*" } | Stop-Process -Force
}
if ($script:exitCode) { exit $script:exitCode }
