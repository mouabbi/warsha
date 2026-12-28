# Ctrl and a click on the name of a file shows it in Explorer. Needs a desktop, and replaces what
# this user had open, so it is for GitHub's machines.
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
Remove-Item (Join-Path $env:APPDATA 'Warsha/workspaces/open.json*') -ErrorAction Ignore
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Links -Name Native -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
'@
$explorer = New-Object -ComObject Shell.Application
function Get-Folders { @($explorer.Windows() | ForEach-Object { $_.LocationURL }) }

$process = Start-Process $program -PassThru
$null = $process.Handle
Start-Sleep -Seconds 7
$process.Refresh()
$window = $process.MainWindowHandle
if ([Links.Native]::GetForegroundWindow() -ne $window) { throw 'The window is not in front.' }
[System.Windows.Forms.SendKeys]::SendWait("cd C:\Windows; cls; 'System32\drivers\etc\hosts:3 is a file'~")
Start-Sleep -Seconds 3
$rect = New-Object Links.Native+Rect
$null = [Links.Native]::GetWindowRect($window, [ref]$rect)
$x = $rect.Left + 320; $y = $rect.Top + 101
try {
    # Without Ctrl, a click selects and opens nothing.
    $null = [Links.Native]::SetCursorPos($x, $y)
    Start-Sleep -Milliseconds 500
    [Links.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
    [Links.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Seconds 2
    $before = Get-Folders
    [Links.Native]::keybd_event(0x11, 0x1d, 0, [IntPtr]::Zero)
    Start-Sleep -Seconds 1
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save((Join-Path (Get-Location) 'screenshot-link.png'), [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose(); $image.Dispose()
    [Links.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
    [Links.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
} finally {
    [Links.Native]::keybd_event(0x11, 0x1d, 2, [IntPtr]::Zero)
}
$wanted = 'file:///C:/Windows/System32/drivers/etc'
foreach ($wait in 1..30) { if ((Get-Folders) -contains $wanted) { break }; Start-Sleep -Milliseconds 500 }
$after = Get-Folders
$explorer.Windows() | Where-Object { $_.LocationURL -eq $wanted } | ForEach-Object { $_.Quit() }
$process.Refresh()
if ($process.HasExited) { throw 'The program ended.' }
Stop-Process -Id $process.Id -Force
if ($before -contains $wanted) { throw 'A click without Ctrl opened the folder.' }
if ($after -notcontains $wanted) { throw "Explorer shows '$after'." }
Write-Output 'Ctrl and a click showed the file in Explorer.'
