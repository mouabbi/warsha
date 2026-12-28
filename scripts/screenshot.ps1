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
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
[DllImport("user32.dll")] public static extern uint MapVirtualKey(uint key, uint type);
'@
# The colour of the empty part of the sidebar. A question makes everything behind it darker.
function Get-Shade([IntPtr]$Window) {
    $rect = New-Object Warsha.Native+Rect
    $null = [Warsha.Native]::GetWindowRect($Window, [ref]$rect)
    $image = New-Object System.Drawing.Bitmap 1, 1
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($rect.Left + 130, $rect.Bottom - 60, 0, 0, $image.Size)
    $color = $image.GetPixel(0, 0)
    $graphics.Dispose(); $image.Dispose()
    $color.R + $color.G + $color.B
}
# Waits until the question is on the screen, or gone. Keys that come earlier are lost.
function Wait-Question([IntPtr]$Window, [int]$Plain, [bool]$Open) {
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    while (((Get-Shade $Window) -lt $Plain - 15) -ne $Open) {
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
# A second terminal beside the first one takes the focus and runs something.
$split = 'split.txt'
Remove-Item $split -ErrorAction Ignore
[System.Windows.Forms.SendKeys]::SendWait('^+d')
Start-Sleep -Seconds 6
$place = (Join-Path (Get-Location) $split)
[System.Windows.Forms.SendKeys]::SendWait("Set-Content '$place' beside~")
Start-Sleep -Seconds 3
# A new workspace, which closes again after the question. The focus comes back.
$back = 'back.txt'
Remove-Item $back -ErrorAction Ignore
[System.Windows.Forms.SendKeys]::SendWait('^+t')
Start-Sleep -Seconds 5
$plain = Get-Shade $window
[System.Windows.Forms.SendKeys]::SendWait('^+w')
Wait-Question $window $plain $true
[System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
Wait-Question $window $plain $false
# The palette is open when the question comes, and Escape cancels. The focus must not stay in the palette.
[System.Windows.Forms.SendKeys]::SendWait('^+p')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('%{F4}')
Wait-Question $window $plain $true
[System.Windows.Forms.SendKeys]::SendWait('{ESC}')
Wait-Question $window $plain $false
$place = (Join-Path (Get-Location) $back)
[System.Windows.Forms.SendKeys]::SendWait("Set-Content '$place' again~")
Start-Sleep -Seconds 3
$process.Refresh()
if ($process.HasExited) {
    Get-Content 'warsha-errors.txt' | Write-Output
    throw "The program ended by itself with code $($process.ExitCode)."
}
$title = $process.MainWindowTitle
$area = [System.Windows.Forms.SystemInformation]::VirtualScreen
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) $Out), [System.Drawing.Imaging.ImageFormat]::Png)
$colors = @{}
$rect = New-Object Warsha.Native+Rect
$null = [Warsha.Native]::GetWindowRect($window, [ref]$rect)
$stepX = ($rect.Right - $rect.Left - 40) / 100; $stepY = ($rect.Bottom - $rect.Top - 60) / 70
foreach ($x in 0..99) { foreach ($y in 0..69) { 
    $left = [Math]::Max(0, [Math]::Min($image.Width - 1, [int]($rect.Left + 20 + $x * $stepX)))
    $top = [Math]::Max(0, [Math]::Min($image.Height - 1, [int]($rect.Top + 50 + $y * $stepY)))
    $colors[$image.GetPixel($left, $top).ToArgb()] = $true
 } }
$graphics.Dispose(); $image.Dispose()
# The theme panel: the next theme is seen at once, and is in the settings. Then the first one again.
$settings = Join-Path $env:APPDATA 'Warsha/settings.json'
[System.Windows.Forms.SendKeys]::SendWait('^,')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('{RIGHT}')
Start-Sleep -Seconds 2
$chosen = (Get-Content $settings -Raw -ErrorAction Ignore | ConvertFrom-Json).appearance.theme
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) 'screenshot-themes.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
# The search in the panel, and the first result with an arrow. Then all again.
[System.Windows.Forms.SendKeys]::SendWait('gruvbox dark{RIGHT}')
Start-Sleep -Seconds 2
$searched = (Get-Content $settings -Raw | ConvertFrom-Json).appearance.theme
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) 'screenshot-search.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
[System.Windows.Forms.SendKeys]::SendWait('^a{BACKSPACE}midnight{RIGHT}^a{BACKSPACE}')
Start-Sleep -Seconds 1
# The size of the text, while the panel is open. The keys are plus and zero of the main block.
foreach ($key in 0xBB, 0xBB, 0x30, 0xBB) {
    Send-Key 0x11 $false; Send-Key $key $false; Send-Key $key $true; Send-Key 0x11 $true
}
Start-Sleep -Seconds 2
$size = (Get-Content $settings -Raw | ConvertFrom-Json).terminal.font_size
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) 'screenshot-larger.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
Send-Key 0x11 $false; Send-Key 0x30 $false; Send-Key 0x30 $true; Send-Key 0x11 $true
Start-Sleep -Seconds 1
# A mistake that a person makes in the file is kept as a copy, and a message tells it.
$mistake = '{"version":1,}'
Set-Content $settings $mistake
[System.Windows.Forms.SendKeys]::SendWait('{LEFT}')
Start-Sleep -Seconds 2
$repaired = (Get-Content $settings -Raw | ConvertFrom-Json).appearance.theme
$kept = Get-Content "$settings.damaged-1" -ErrorAction Ignore
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) 'screenshot-notice.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
# A shortcut that moves the focus closes the panel, so the keys below reach a terminal.
[System.Windows.Forms.SendKeys]::SendWait('%{LEFT}')
Start-Sleep -Seconds 1
# The command palette finds a theme, and Enter chooses it.
$found = foreach ($name in 'nord', 'graphite') {
    [System.Windows.Forms.SendKeys]::SendWait('^+k')
    Start-Sleep -Seconds 1
    # Graphite is the second theme, one step down.
    [System.Windows.Forms.SendKeys]::SendWait($(if ($name -eq 'nord') { 'theme nord' } else { 'theme{DOWN}{DOWN}{UP}' }))
    Start-Sleep -Seconds 1
    if ($name -eq 'nord') {
        $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
        $graphics = [System.Drawing.Graphics]::FromImage($image)
        $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
        $image.Save((Join-Path (Get-Location) 'screenshot-palette.png'), [System.Drawing.Imaging.ImageFormat]::Png)
        $graphics.Dispose(); $image.Dispose()
    }
    [System.Windows.Forms.SendKeys]::SendWait('~')
    Start-Sleep -Seconds 2
    (Get-Content $settings -Raw | ConvertFrom-Json).appearance.theme
}
# Escape closes it too.
[System.Windows.Forms.SendKeys]::SendWait('^+k')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('not for the terminal{ESC}')
Start-Sleep -Seconds 1
$after = 'after.txt'
Remove-Item $after -ErrorAction Ignore
$place = (Join-Path (Get-Location) $after)
[System.Windows.Forms.SendKeys]::SendWait("Set-Content '$place' typed~")
Start-Sleep -Seconds 3
# The right terminal goes to the left of the other one. Its shell keeps running and has the focus.
$shells = 'shells.txt'
Remove-Item $shells -ErrorAction Ignore
$place = (Join-Path (Get-Location) $shells)
[System.Windows.Forms.SendKeys]::SendWait('%{RIGHT}')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait("Add-Content '$place' `$PID~")
Start-Sleep -Seconds 3
$null = [Warsha.Native]::GetWindowRect($window, [ref]$rect)
$y = $rect.Top + 61
$null = [Warsha.Native]::SetCursorPos($rect.Right - 200, $y)
Start-Sleep -Milliseconds 300
[Warsha.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
foreach ($step in 1..10) {
    $x = ($rect.Right - 200) + ($rect.Left + 275 - ($rect.Right - 200)) * $step / 10
    $null = [Warsha.Native]::SetCursorPos([int]$x, $y + 25 * $step)
    Start-Sleep -Milliseconds 100
}
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) 'screenshot-drag.png'), [System.Drawing.Imaging.ImageFormat]::Png)
[Warsha.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait("Add-Content '$place' `$PID~")
Start-Sleep -Seconds 3
# Now the other one is at its right.
[System.Windows.Forms.SendKeys]::SendWait('%{RIGHT}')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait("Add-Content '$place' `$PID~")
Start-Sleep -Seconds 3
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) 'screenshot-dropped.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
# The mouse selects text. A long line that takes several rows is copied as one. The mouse is right of
# the first row, which is short, and then in the second one, where the long line begins.
function Move-Mouse([int]$X, [int]$Y) {
    $null = [Warsha.Native]::SetCursorPos($X, $Y)
    Start-Sleep -Milliseconds 50
}
[System.Windows.Forms.SendKeys]::SendWait("cls; 'short'; '0123456789' * 30~")
Start-Sleep -Seconds 3
$null = [Warsha.Native]::GetWindowRect($window, [ref]$rect)
$x = $rect.Right - 200; $first = $rect.Top + 101; $second = $first + 19
[System.Windows.Forms.Clipboard]::SetText('nothing')
Move-Mouse $x $second
foreach ($click in 1..3) {
    [Warsha.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
    [Warsha.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
}
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('^c')
Start-Sleep -Seconds 1
$line = [System.Windows.Forms.Clipboard]::GetText()
# Longer than a double click takes, so that the next one is not the fourth click.
Start-Sleep -Seconds 1
Move-Mouse $x $first
[Warsha.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
foreach ($step in 1..5) { Move-Mouse ($x - 10 * $step) ($first + [int](19 * $step / 5)) }
[Warsha.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
Start-Sleep -Seconds 1
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) 'screenshot-selected.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
[System.Windows.Forms.SendKeys]::SendWait('^+c')
Start-Sleep -Seconds 1
$part = [System.Windows.Forms.Clipboard]::GetText()
# Finding text selects it. After Escape it can be copied.
[System.Windows.Forms.SendKeys]::SendWait('^+f')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('789')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('~~')
Start-Sleep -Seconds 1
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) 'screenshot-find.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
[System.Windows.Forms.SendKeys]::SendWait('{ESC}')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('^+f')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('short{ESC}')
Start-Sleep -Seconds 1
[System.Windows.Forms.SendKeys]::SendWait('^c')
Start-Sleep -Seconds 1
$word = [System.Windows.Forms.Clipboard]::GetText()
# A program that asks for the mouse gets a click in the third row.
$mouse = 'mouse.txt'
Remove-Item $mouse, "$mouse.ready" -ErrorAction Ignore
$place = Join-Path (Get-Location) $mouse
$asks = (Resolve-Path (Join-Path $PSScriptRoot 'mouse.ps1')).Path
[System.Windows.Forms.SendKeys]::SendWait("powershell -NoProfile -ExecutionPolicy Bypass -File '$asks'  '$place'~")
# Two spaces: on this keyboard, `'` takes the first one.
foreach ($wait in 1..60) { if (Test-Path "$mouse.ready") { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 1
Move-Mouse $x ($first + 40)
[Warsha.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
Start-Sleep -Milliseconds 100
[Warsha.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
Start-Sleep -Seconds 2
[System.Windows.Forms.SendKeys]::SendWait('%{F4}')
# Programs run, so it asks. Enter means yes.
Start-Sleep -Seconds 3
$process.Refresh()
if ($process.HasExited) { throw 'The window closed without a question while programs ran.' }
[System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
if (-not $process.WaitForExit(10000)) {
    Stop-Process -Id $process.Id
    throw 'Alt+F4 and then Enter did not close the program.'
}
if ($process.ExitCode -ne 0) { throw "The program ended with code $($process.ExitCode) when it was closed." }
Start-Sleep -Seconds 3
# Others, such as Windows Terminal, have one too.
$folder = Split-Path (Resolve-Path $program).Path
$left = Get-Process OpenConsole -ErrorAction Ignore | Where-Object { $_.Path -and (Split-Path $_.Path) -eq $folder }
if ($left) { throw "The console host still runs after the window closed." }
if (-not $hasLayout) { throw 'The keyboard for the accent test is missing.' }
$accent = Get-Content $typed -ErrorAction Ignore
if ($accent -cne '~') { throw "``~`` and then Enter gave '$accent'." }
if ((Get-Content $next -ErrorAction Ignore) -cne 'once') { throw 'The accent came twice.' }
if ((Get-Content $split -ErrorAction Ignore) -cne 'beside') { throw 'The second terminal did not run its command.' }
if ((Get-Content $back -ErrorAction Ignore) -cne 'again') { throw 'The focus did not come back after a workspace closed.' }
if ($chosen -cne 'midnight') { throw "The settings have the theme '$chosen'." }
if ($searched -cne 'Gruvbox Dark') { throw "The search in the panel chose '$searched'." }
if ($size -ne 15) { throw "The settings have the text size '$size'." }
if ($repaired -cne 'graphite') { throw "After a mistake in the file, the settings have the theme '$repaired'." }
if ($kept -cne $mistake) { throw 'The file with the mistake was not kept.' }
if ("$found" -cne 'nord graphite') { throw "The command palette chose the themes '$found'." }
if ((Get-Content $after -ErrorAction Ignore) -cne 'typed') { throw 'The keys did not go back to the terminal after the theme panel and the palette.' }
$ids = @(Get-Content $shells -ErrorAction Ignore)
if ($ids.Count -ne 3 -or $ids[0] -ne $ids[1] -or $ids[1] -eq $ids[2]) { throw "After the drag, the shells were '$ids'." }
if ($line -cne '0123456789' * 30) { throw "Three clicks copied '$line'." }
$click = Get-Content $mouse -ErrorAction Ignore
if ($click -cnotmatch '^ESC\[<0;(\d+);3MESC\[<0;\1;3m$') { throw "The program got '$click' for a click." }
if ($word -cne 'short') { throw "The search selected '$word'." }
if ($part -cnotmatch '^\r\n[0-9]{3,200}$') { throw "The mouse selected '$part'." }
Write-Output "Window '$title' on a screen of $($area.Width) x $($area.Height), $($colors.Count) colours."
if (-not $title) { throw 'The program runs, but has no window.' }
if ($colors.Count -lt 20) { throw 'The window is empty.' }
