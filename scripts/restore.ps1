# After a forced stop, the workspaces, their terminals and the folders come back, and only the
# workspace in view starts its shells. Needs a desktop, and replaces what this user had open, so it
# is for GitHub's machines.
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
$file = Join-Path $env:APPDATA 'Warsha/workspaces/open.json'
Remove-Item "$file*" -ErrorAction Ignore
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Restore -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
'@
$here = (Get-Location).Path
# Reports a folder, as shells with an integration do.
$report = Join-Path $here 'report.ps1'
Set-Content $report '[Console]::Write([string][char]27 + "]9;9;C:\Windows" + [char]7)'

function Start-Warsha {
    $process = Start-Process $program -PassThru
    $null = $process.Handle
    Start-Sleep -Seconds 7
    $process.Refresh()
    if ($process.HasExited) { throw "The program ended with code $($process.ExitCode)." }
    if ([Restore.Native]::GetForegroundWindow() -ne $process.MainWindowHandle) { throw 'The window is not in front.' }
    $process
}
function Send([string]$Keys, [int]$Seconds) {
    [System.Windows.Forms.SendKeys]::SendWait($Keys)
    Start-Sleep -Seconds $Seconds
}
function Get-Shells($process) {
    @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id) AND Name = 'powershell.exe'").Count
}
function Save-Picture([string]$Name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save((Join-Path $here $Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose(); $image.Dispose()
}

# One workspace with two terminals, and another one in view. Then the program is killed.
$process = Start-Warsha
Send "& '$report'~" 2
Send '^+d' 5
Send '^+t' 5
$first = Get-Shells $process
Stop-Process -Id $process.Id -Force
$process.WaitForExit()
$saved = (Get-Content $file -Raw | ConvertFrom-Json).windows[0]
$folder = $saved.workspaces[0].panes.'1'.folder
Write-Output "Before: $first shells, $($saved.workspaces.Count) workspaces, folder '$folder'."
if ($first -ne 3) { throw "There were $first shells." }
if ($saved.workspaces.Count -ne 2 -or $folder -cne 'C:\Windows') { throw 'The file does not hold what was open.' }

$process = Start-Warsha
Save-Picture 'screenshot-restored.png'
$second = Get-Shells $process
if ($second -ne 1) { throw "After the start there were $second shells, not only the one in view." }

# A second copy starts with something new, and leaves the file alone.
$before = Get-Content $file -Raw
$other = Start-Warsha
Send '^+d' 5
$shells = Get-Shells $other
Stop-Process -Id $other.Id -Force
$other.WaitForExit()
Start-Sleep -Seconds 1
if ($shells -ne 2) { throw "The second copy had $shells shells." }
if ((Get-Content $file -Raw) -cne $before) { throw 'The second copy changed the file.' }

# Closing the workspace in view shows the first one, whose shells start now. The left one is in its folder.
$shell = New-Object -ComObject WScript.Shell
$null = $shell.AppActivate($process.Id)
Start-Sleep -Seconds 1
Send '^+w' 3
Send '{ENTER}' 7
$third = Get-Shells $process
if ($third -ne 2) { throw "In the first workspace there were $third shells." }
$where = Join-Path $here 'where.txt'
Remove-Item $where -ErrorAction Ignore
Send '%{LEFT}' 1
Send "Set-Content '$where' {(}Get-Location{)}.Path~" 3
Save-Picture 'screenshot-folders.png'
$folder = Get-Content $where -ErrorAction Ignore
if ($folder -cne 'C:\Windows') { throw "The terminal came back in '$folder'." }
Stop-Process -Id $process.Id -Force
Remove-Item "$file*", $report
Write-Output 'Everything came back.'
