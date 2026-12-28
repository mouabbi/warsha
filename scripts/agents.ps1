# The + button shows what can be started, and an agent starts in the folder of the active terminal. A
# small file stands for the agent. Needs a desktop, and replaces what this user had open, so it is for
# GitHub's machines.
# Then the sidebar: the menu of a workspace gives it a name, and its arrow hides the terminals.
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
Remove-Item (Join-Path $env:APPDATA 'Warsha/workspaces/open.json*') -ErrorAction Ignore
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Agents -Name Native -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
'@
$here = (Get-Location).Path
$started = Join-Path $here 'agent.txt'
Remove-Item $started -ErrorAction Ignore
# Where the installer of Claude Code puts it, which is not in `PATH` here.
$folder = Join-Path $env:USERPROFILE '.local\bin'
$agent = Join-Path $folder 'claude.cmd'
if ((Test-Path $agent) -or (Get-Command claude -ErrorAction Ignore)) { throw 'There is an agent already.' }
$null = New-Item -ItemType Directory -Force $folder
Set-Content $agent "@echo This stands for Claude Code.`r`n@cd > `"$started`""
function Send([string]$Keys, [int]$Seconds) {
    [System.Windows.Forms.SendKeys]::SendWait($Keys)
    Start-Sleep -Seconds $Seconds
}
# The left button, or the right one.
function Click([int]$X, [int]$Y, [switch]$Right) {
    $null = [Agents.Native]::SetCursorPos($X, $Y)
    Start-Sleep -Milliseconds 300
    $down = if ($Right) { 8 } else { 2 }
    [Agents.Native]::mouse_event($down, 0, 0, 0, [IntPtr]::Zero)
    [Agents.Native]::mouse_event(2 * $down, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Seconds 1
}
function Save-Screen([string]$Name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $graphics.Dispose()
    $image.Save((Join-Path $here $Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $image.Dispose()
}

# Another font than the usual one, for the pictures.
$settings = Join-Path $env:APPDATA 'Warsha/settings.json'
Set-Content $settings '{ "version": 1, "terminal": { "font": "Consolas", "cursor_blinks": true, "thicker_text": true } }'
$process = Start-Process $program -PassThru
$null = $process.Handle
Start-Sleep -Seconds 7
$process.Refresh()
if ([Agents.Native]::GetForegroundWindow() -ne $process.MainWindowHandle) { throw 'The window is not in front.' }
Send 'cls; cd C:\Windows~' 2
$rect = New-Object Agents.Native+Rect
$null = [Agents.Native]::GetWindowRect($process.MainWindowHandle, [ref]$rect)
# The place of the cursor, for three seconds. Nothing else changes there.
$clock = [System.Diagnostics.Stopwatch]::StartNew()
$looks = while ($clock.ElapsedMilliseconds -lt 3000) {
    $image = New-Object System.Drawing.Bitmap 24, 20
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($rect.Left + 380, $rect.Top + 90, 0, 0, $image.Size)
    $sum = 0
    foreach ($x in 0..23) { $color = $image.GetPixel($x, 10); $sum += $color.R + $color.G + $color.B }
    $graphics.Dispose(); $image.Dispose()
    $sum
    Start-Sleep -Milliseconds 100
}
$changes = (1..($looks.Count - 1) | Where-Object { $looks[$_] -ne $looks[$_ - 1] }).Count
Click ($rect.Right - 87) ($rect.Top + 22)
Save-Screen 'screenshot-new.png'
# Without the menu this would go to the terminal, which does not know `claude`.
Send 'start claude~' 1
for ($i = 0; $i -lt 40 -and -not (Test-Path $started); $i++) { Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 1
Save-Screen 'screenshot-agent.png'
$place = if (Test-Path $started) { (Get-Content $started -Raw).Trim() }
Click ($rect.Left + 100) ($rect.Top + 129) -Right
Save-Screen 'screenshot-menu.png'
Send '{DOWN}~' 1
Send 'web site~' 1
Click ($rect.Left + 215) ($rect.Top + 129)
Start-Sleep -Seconds 1
Save-Screen 'screenshot-collapsed.png'
Send '^,' 2
Save-Screen 'screenshot-font.png'
Send '{ESC}' 1
$saved = Get-Content (Join-Path $env:APPDATA 'Warsha/workspaces/open.json') -Raw
# A second workspace, and then the first one closes with both of its terminals: the question, and Enter.
Send '^+t' 3
Click ($rect.Left + 100) ($rect.Top + 129)
Send '^+q' 3
Save-Screen 'screenshot-close.png'
$asking = Get-Content (Join-Path $env:APPDATA 'Warsha/workspaces/open.json') -Raw
Send '~' 3
$left = (Get-Content (Join-Path $env:APPDATA 'Warsha/workspaces/open.json') -Raw)
$process.Refresh()
if ($process.HasExited) { throw 'The program ended with the workspace.' }
# Another shell from the menu, which tells its folder.
Click ($rect.Right - 87) ($rect.Top + 22)
Send 'open git bash~' 12
Send 'cd /c/Windows/System32~' 4
Save-Screen 'screenshot-shell.png'
$bash = Get-Content (Join-Path $env:APPDATA 'Warsha/workspaces/open.json') -Raw
# After a forced stop, it is Git Bash again and not PowerShell.
Stop-Process -Id $process.Id -Force
$process.WaitForExit()
$process = Start-Process $program -PassThru
$null = $process.Handle
Start-Sleep -Seconds 12
Save-Screen 'screenshot-again.png'
$after = Get-Content (Join-Path $env:APPDATA 'Warsha/workspaces/open.json') -Raw
$again = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id)").Name
# Beside Git Bash opens another one.
Send '^+s' 8
Save-Screen 'screenshot-beside.png'
$beside = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id) AND Name = 'bash.exe'").Count
Stop-Process -Id $process.Id -Force
Remove-Item $agent, $started -ErrorAction Ignore
if ($place -ne 'C:\Windows') { throw "The agent started in '$place'." }
if ($saved -notmatch '"name":\s*"web site"') { throw "The menu gave no name: $saved" }
if ($saved -notmatch '"collapsed":\s*true') { throw "The arrow hid nothing: $saved" }
if ($changes -lt 3 -or $changes -gt 8) { throw "The cursor changed $changes times in three seconds: $looks" }
Write-Output "The cursor blinked: $changes changes in three seconds."
if ($asking -notmatch 'web site') { throw 'The workspace closed without a question.' }
if ($left -match 'web site' -or $left -notmatch '"number":\s*2') { throw "Not only the first workspace closed: $left" }
Write-Output 'A workspace closed with its terminals.'
if ($bash -notmatch 'Windows\\\\System32') { throw "Git Bash did not tell its folder: $bash" }
Write-Output 'Git Bash started from the menu, and told its folder.'
if ($again -notcontains 'bash.exe' -or $again -notcontains 'powershell.exe') { throw "After the restart there were: $again" }
if ($after -notmatch 'Windows\\\\System32') { throw "Git Bash came back in another folder: $after" }
Write-Output 'It came back after a restart.'
if ($beside -ne 2) { throw "After the split there were $beside of Git Bash." }
Write-Output 'The menu gave a name, and the arrow hid the terminals.'
Write-Output 'The agent started in the folder of the active terminal.'
