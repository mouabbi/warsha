# After a forced stop, the workspaces, their terminals and the folders come back, and only the
# workspace in view starts its shells. Needs a desktop, and replaces what this user had open, so it
# is for GitHub's machines.
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
$file = Join-Path $env:APPDATA 'Warsha/workspaces/open.json'
Remove-Item "$file*" -ErrorAction Ignore
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Restore -Name Native -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
'@
$here = (Get-Location).Path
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
Send 'cd C:\Windows~' 2
Send '^+d' 5
Send '^+t' 5
# Typing replaces the name, and Enter goes back to the terminal.
Send '^+u' 1
Send 'web~' 2
$named = Join-Path $here 'named.txt'
Remove-Item $named -ErrorAction Ignore
Send "Set-Content '$named' back~" 3
$first = Get-Shells $process
Stop-Process -Id $process.Id -Force
$process.WaitForExit()
$saved = (Get-Content $file -Raw | ConvertFrom-Json).windows[0]
$folder = $saved.workspaces[0].panes.'1'.folder
Write-Output "Before: $first shells, $($saved.workspaces.Count) workspaces, folder '$folder'."
if ($saved.workspaces[1].name -cne 'web') { throw "The workspace has the name '$($saved.workspaces[1].name)'." }
if ((Get-Content $named -ErrorAction Ignore) -cne 'back') { throw 'The keys did not go back to the terminal after the name.' }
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

# Closing the workspace in view shows the first one, whose shells start now.
$shell = New-Object -ComObject WScript.Shell
$null = $shell.AppActivate($process.Id)
Start-Sleep -Seconds 1
Send '^+w' 3
Send '{ENTER}' 7
$third = Get-Shells $process
if ($third -ne 2) { throw "In the first workspace there were $third shells." }
$where = Join-Path $here 'where.txt'
Remove-Item $where -ErrorAction Ignore
# The one on the right was split from it, so it has the same folder.
Send "Set-Content '$where' {(}Get-Location{)}.Path~" 3
Save-Picture 'screenshot-folders.png'
# In focus mode, the terminals get the room of the bars. A click on the thin bar ends it.
$heights = foreach ($step in 1..3) {
    Remove-Item $named -ErrorAction Ignore
    Send "Set-Content '$named' {(}[Console]::WindowHeight{)}~" 3
    Get-Content $named -ErrorAction Ignore
    if ($step -eq 1) { Send '{F11}' 2 }
    if ($step -eq 2) {
        Save-Picture 'screenshot-focus.png'
        $rect = New-Object Restore.Native+Rect
        $null = [Restore.Native]::GetWindowRect($process.MainWindowHandle, [ref]$rect)
        $null = [Restore.Native]::SetCursorPos(($rect.Left + $rect.Right) / 2, $rect.Top + 14)
        Start-Sleep -Milliseconds 500
        [Restore.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
        [Restore.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
        Start-Sleep -Seconds 2
    }
}
# The search for terminals goes from the left one to the second one of the workspace with this name.
Send '%{LEFT}' 1
Send '^+u' 1
Send 'api~' 1
Send '^+p' 1
Send 'api windows 2' 1
Save-Picture 'screenshot-terminals.png'
Send '~' 1
Remove-Item $named -ErrorAction Ignore
Send "Set-Content '$named' `$PID~" 3
Send '%{LEFT}' 1
Send "Add-Content '$named' `$PID~" 3
# Back to the second one, and forward again.
Send '^+o' 1
Send "Add-Content '$named' `$PID~" 3
Send '^+i' 1
Send "Add-Content '$named' `$PID~" 3
$both = @(Get-Content $named -ErrorAction Ignore)
$null = [Restore.Native]::SetWindowPos($process.MainWindowHandle, [IntPtr]::Zero, 40, 40, 480, 400, 0x4)
Start-Sleep -Seconds 2
Save-Picture 'screenshot-small.png'
if ([int]$heights[1] -le [int]$heights[0] -or $heights[2] -ne $heights[0]) { throw "The heights were '$heights'." }
if ($both.Count -ne 4) { throw "The four numbers were '$both'." }
if ($both[0] -eq $both[1]) { throw "The search for terminals chose '$both'." }
if ($both[2] -ne $both[0] -or $both[3] -ne $both[1]) { throw "Back and forward went to '$both'." }
$folder = Get-Content $where -ErrorAction Ignore
if ($folder -cne 'C:\Windows') { throw "The terminal came back in '$folder'." }
Stop-Process -Id $process.Id -Force
Remove-Item "$file*", $where, $named
Write-Output 'Everything came back.'
