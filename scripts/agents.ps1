# The + button shows what can be started, and an agent starts in the folder of the active terminal. A
# small file stands for the agent. Needs a desktop, and replaces what this user had open, so it is for
# GitHub's machines.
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
function Save-Screen([string]$Name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $graphics.Dispose()
    $image.Save((Join-Path $here $Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $image.Dispose()
}

$process = Start-Process $program -PassThru
$null = $process.Handle
Start-Sleep -Seconds 7
$process.Refresh()
if ([Agents.Native]::GetForegroundWindow() -ne $process.MainWindowHandle) { throw 'The window is not in front.' }
Send 'cls; cd C:\Windows~' 2
$rect = New-Object Agents.Native+Rect
$null = [Agents.Native]::GetWindowRect($process.MainWindowHandle, [ref]$rect)
$null = [Agents.Native]::SetCursorPos($rect.Right - 87, $rect.Top + 22)
Start-Sleep -Milliseconds 300
[Agents.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
[Agents.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
Start-Sleep -Seconds 1
Save-Screen 'screenshot-new.png'
# Without the menu this would go to the terminal, which does not know `claude`.
Send 'start claude~' 1
for ($i = 0; $i -lt 40 -and -not (Test-Path $started); $i++) { Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 1
Save-Screen 'screenshot-agent.png'
$place = if (Test-Path $started) { (Get-Content $started -Raw).Trim() }
Stop-Process -Id $process.Id -Force
Remove-Item $agent, $started -ErrorAction Ignore
if ($place -ne 'C:\Windows') { throw "The agent started in '$place'." }
Write-Output 'The agent started in the folder of the active terminal.'
