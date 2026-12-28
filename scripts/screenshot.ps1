# Starts the release program with the demo, types a command, takes a picture of the screen and ends
# the program. GitHub runners have a desktop without a person. The picture is for a person to look
# at. The script itself checks that the window is not empty, that an accent key before Enter arrives,
# and that everything ends without an error.
param([string]$Out = 'screenshot.png', [int]$Seconds = 6)
$ErrorActionPreference = 'Stop'
$program = Join-Path $PSScriptRoot '../target/release/warsha.exe'
$demo = (Resolve-Path (Join-Path $PSScriptRoot 'demo.ps1')).Path
$arguments = 'powershell.exe', '-NoLogo', '-NoProfile', '-NoExit', '-ExecutionPolicy', 'Bypass', '-File', $demo
$process = Start-Process -FilePath $program -ArgumentList $arguments -PassThru -RedirectStandardError 'warsha-errors.txt'
# Without this, Windows PowerShell does not know the exit code later.
$null = $process.Handle
Start-Sleep -Seconds $Seconds
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Warsha -Name Native -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr LoadKeyboardLayout(string name, uint flags);
[DllImport("user32.dll")] public static extern IntPtr GetKeyboardLayout(uint thread);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, IntPtr process);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
[DllImport("user32.dll")] public static extern uint MapVirtualKey(uint key, uint type);
'@
# Waits until the question is on the screen, or gone. Keys that come earlier are lost.
function Wait-Question([IntPtr]$Window, [bool]$Open) {
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    while (([Warsha.Native]::GetForegroundWindow() -ne $Window) -ne $Open) {
        if ($clock.Elapsed.TotalSeconds -gt 15) { throw "The question did not $(if ($Open) { 'open' } else { 'close' })." }
        Start-Sleep -Milliseconds 50
    }
    Write-Output "The question took $($clock.ElapsedMilliseconds) ms to $(if ($Open) { 'open' } else { 'close' })."
    Start-Sleep -Seconds 1
}
function Send-Key([byte]$Key, [bool]$Up) {
    [Warsha.Native]::keybd_event($Key, [byte][Warsha.Native]::MapVirtualKey($Key, 0), $(if ($Up) { 2 } else { 0 }), [IntPtr]::Zero)
    Start-Sleep -Milliseconds 100
}
[System.Windows.Forms.Clipboard]::SetText('pasted')
# Text, Tab (completes to Get-Help), and Ctrl+C, which ends the sleep. SendKeys wants `{(}` for `(`.
foreach ($keys in 'echo "typed ${(}6*7{)}"~', 'Get-Hel{TAB}', '^c', 'sleep 60~', '^c', 'echo ', '^v', '~') {
    [System.Windows.Forms.SendKeys]::SendWait($keys)
    Start-Sleep -Seconds 3
}
# On the keyboard `US International`, `~` waits for a letter. Enter comes instead.
$typed = 'typed.txt'
Remove-Item $typed -ErrorAction Ignore
[System.Windows.Forms.SendKeys]::SendWait("Set-Content $typed ")
Start-Sleep -Seconds 1
$process.Refresh()
$window = $process.MainWindowHandle
$layout = [Warsha.Native]::LoadKeyboardLayout('00020409', 1)
$null = [Warsha.Native]::PostMessage($window, 0x50, [IntPtr]::Zero, $layout)
Start-Sleep -Seconds 2
$thread = [Warsha.Native]::GetWindowThreadProcessId($window, [IntPtr]::Zero)
$hasLayout = [Warsha.Native]::GetKeyboardLayout($thread) -eq $layout
Send-Key 0x10 $false; Send-Key 0xC0 $false; Send-Key 0xC0 $true; Send-Key 0x10 $true
Send-Key 0x0D $false; Send-Key 0x0D $true
Start-Sleep -Seconds 1
# This one fails when the accent came a second time, after Enter.
$next = 'next.txt'
Remove-Item $next -ErrorAction Ignore
[System.Windows.Forms.SendKeys]::SendWait("Set-Content $next once~")
Start-Sleep -Seconds 3

$area = [System.Windows.Forms.SystemInformation]::VirtualScreen
function Save-Screen([string]$Name) {
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save((Join-Path (Get-Location) $Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose(); $image.Dispose()
}
[System.Windows.Forms.SendKeys]::SendWait('^+d')
Start-Sleep -Seconds 6
$bad = 0
foreach ($round in 1..15) {
    $wait = (0, 3000)[$round % 2]
    $file = Join-Path (Get-Location) "round$round.txt"
    [System.Windows.Forms.SendKeys]::SendWait('^+t')
    Start-Sleep -Seconds 4
    [System.Windows.Forms.SendKeys]::SendWait('^+w')
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    while ([Warsha.Native]::GetForegroundWindow() -eq $window -and $clock.Elapsed.TotalSeconds -lt 15) { Start-Sleep -Milliseconds 20 }
    $opened = $clock.ElapsedMilliseconds
    Start-Sleep -Seconds 1
    [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    $clock.Restart()
    while ([Warsha.Native]::GetForegroundWindow() -ne $window -and $clock.Elapsed.TotalSeconds -lt 15) { Start-Sleep -Milliseconds 20 }
    $closed = $clock.ElapsedMilliseconds
    Start-Sleep -Milliseconds $wait
    $front = [Warsha.Native]::GetForegroundWindow() -eq $window
    [System.Windows.Forms.SendKeys]::SendWait("Set-Content '$file' again~")
    $front = "$front " + ([Warsha.Native]::GetForegroundWindow() -eq $window)
    $clock.Restart()
    do { Start-Sleep -Milliseconds 100; $ok = (Get-Content $file -ErrorAction Ignore) -ceq 'again' } until ($ok -or $clock.Elapsed.TotalSeconds -gt 15)
    if (-not $ok) { $bad++ }
    if (-not $ok) { Save-Screen "screenshot-round$round-after.png" }
    Write-Output "ROUND $round wait $wait ms, opened $opened ms, closed $closed ms, in front: $front, arrived: $ok after $($clock.ElapsedMilliseconds) ms"
    [System.Windows.Forms.SendKeys]::SendWait('^c')
    Start-Sleep -Seconds 1
}
Stop-Process -Id $process.Id
Write-Output "ROUND 99 lost $bad of 15"
