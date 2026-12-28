# A program that works, and another that waits for the user, get their marks, and a shortcut goes to
# the one that waits. Needs a desktop, and replaces what this user had open, so it is for GitHub's
# machines.
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
Remove-Item (Join-Path $env:APPDATA 'Warsha/workspaces/open.json*') -ErrorAction Ignore
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Status -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
'@
$here = (Get-Location).Path
$ids = Join-Path $here 'status.txt'
# What programs such as agents write. The second one asks a question after some seconds.
$works = Join-Path $here 'works.ps1'
$asks = Join-Path $here 'asks.ps1'
Set-Content $works '[Console]::Write([string][char]27 + "]9;4;3" + [char]7); Start-Sleep 12'
Set-Content $asks 'Start-Sleep 4; [Console]::Write([string][char]27 + "]7501;state=blocked:kind=permission" + [char]27 + "\"); $null = Read-Host "Allow"; Set-Content $args[0] $PID'
Remove-Item $ids -ErrorAction Ignore
function Send([string]$Keys, [int]$Seconds) {
    [System.Windows.Forms.SendKeys]::SendWait($Keys)
    Start-Sleep -Seconds $Seconds
}

$process = Start-Process $program -PassThru
$null = $process.Handle
Start-Sleep -Seconds 7
$process.Refresh()
if ([Status.Native]::GetForegroundWindow() -ne $process.MainWindowHandle) { throw 'The window is not in front.' }
# The one that asks is in another workspace, so nobody sees its question.
Send "cls; powershell -NoProfile -ExecutionPolicy Bypass -File '$asks'  '$ids'~" 1
Send '^+t' 4
Send "cls; & '$works'~" 4
$area = [System.Windows.Forms.SystemInformation]::VirtualScreen
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path $here 'screenshot-status.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
if (Test-Path $ids) { throw 'The question was answered too early.' }
# The answer reaches the program only from its own terminal.
Send '^+j' 1
Send 'yes~' 3
$answered = Test-Path $ids
Stop-Process -Id $process.Id -Force
Remove-Item $works, $asks, $ids -ErrorAction Ignore
if (-not $answered) { throw 'The shortcut did not go to the terminal that waits.' }
Write-Output 'The shortcut went to the terminal that waits.'
