# A program that waits for the user gets an orange mark, and a shortcut goes to it. The picture shows
# the mark of one that works too. Needs a desktop, and replaces what this user had open, so it is for GitHub's
# machines.
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
Remove-Item (Join-Path $env:APPDATA 'Warsha/workspaces/open.json*') -ErrorAction Ignore
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Status -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
'@
$here = (Get-Location).Path
$ids = Join-Path $here 'status.txt'
# What programs such as agents write. The second one asks a question after some seconds.
$asked = Join-Path $here 'asked.txt'
$works = Join-Path $here 'works.ps1'
$asks = Join-Path $here 'asks.ps1'
Set-Content $works 'while ($true) { [Console]::Write([string][char]27 + "]9;4;3" + [char]7); Start-Sleep 5 }'
Set-Content $asks 'Start-Sleep 4; [Console]::Write([string][char]27 + "]7501;state=blocked:kind=permission" + [char]27 + "\"); Set-Content $args[1] 1; $null = Read-Host "Allow"; Set-Content $args[0] $PID'
Remove-Item $ids, $asked -ErrorAction Ignore
function Send([string]$Keys, [int]$Seconds) {
    [System.Windows.Forms.SendKeys]::SendWait($Keys)
    Start-Sleep -Seconds $Seconds
}
function Save-Screen([string]$Name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $graphics.Dispose()
    $image.Save((Join-Path $here $Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $image
}

$process = Start-Process $program -PassThru
$null = $process.Handle
Start-Sleep -Seconds 7
$process.Refresh()
if ([Status.Native]::GetForegroundWindow() -ne $process.MainWindowHandle) { throw 'The window is not in front.' }
# The one that asks is in another workspace, so nobody sees its question.
# No quotes: on the keyboard of GitHub's machines, a quote and a space make only a quote.
Send "cls; powershell -NoProfile -ExecutionPolicy Bypass -File $asks $ids $asked~" 1
Send '^+t' 4
Send "cls; & $works~" 3
for ($i = 0; $i -lt 60 -and -not (Test-Path $asked); $i++) { Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 1
$image = Save-Screen 'screenshot-status.png'
if (-not (Test-Path $asked)) {
    Send '^+p' 1
    Send 'workspace 1~' 2
    (Save-Screen 'screenshot-asks.png').Dispose()
    throw 'The program did not ask.'
}
# The sidebar, where nothing else is orange.
$orange = 0
foreach ($x in 45..268) { foreach ($y in 70..680) {
    $color = $image.GetPixel($x, $y)
    if ($color.R -gt 200 -and $color.G -gt 110 -and $color.G -lt 175 -and $color.B -lt 60) { $orange++ }
} }
$image.Dispose()
if (Test-Path $ids) { throw 'The question was answered too early.' }
# The window was in front, so Windows had nothing to tell.
function Get-Messages { [int](powershell -NoProfile -Command "`$null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]; try { @([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('Warsha.Terminal')).Count } catch { 0 }") }
$early = Get-Messages
# The menu shows the same one.
Send '^+a' 1
(Save-Screen 'screenshot-waiting.png').Dispose()
Send '{ESC}' 1
# The answer reaches the program only from its own terminal.
Send '^+j' 1
Send 'yes~' 3
$answered = Test-Path $ids
# The same question again, while the window is minimized.
Remove-Item $asked
Send "cls; powershell -NoProfile -ExecutionPolicy Bypass -File $asks $ids $asked~" 1
$null = [Status.Native]::ShowWindow($process.MainWindowHandle, 6)
for ($i = 0; $i -lt 60 -and -not (Test-Path $asked); $i++) { Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 2
$told = Get-Messages
(Save-Screen 'screenshot-message.png').Dispose()
# Back at the terminal, the message is over.
$null = [Status.Native]::ShowWindow($process.MainWindowHandle, 9)
$null = [Status.Native]::SetForegroundWindow($process.MainWindowHandle)
Start-Sleep -Seconds 3
$left = Get-Messages
Stop-Process -Id $process.Id -Force
Remove-Item $works, $asks, $asked, $ids -ErrorAction Ignore
if ($orange -lt 5) { throw "The mark of the program that waits is missing: $orange orange points." }
if (-not $answered) { throw 'The shortcut did not go to the terminal that waits.' }
if ($early -ne 0 -or $told -ne 1 -or $left -ne 0) { throw "Messages of Windows: $early in front, $told minimized, $left after coming back." }
Write-Output 'Windows told about the question while the window was minimized, and only then.'
Write-Output "The mark was there ($orange orange points), and the shortcut went to the terminal that waits."
