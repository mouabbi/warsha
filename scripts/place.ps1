# The window opens where it was closed: moved, maximized, and after its screen is gone. Needs a
# desktop, and replaces the saved place of the window of this user, so it is for GitHub's machines.
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
$file = Join-Path $env:APPDATA 'Warsha/workspaces/open.json'
Remove-Item "$file*" -ErrorAction Ignore
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace Place -Name Native -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
[DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
'@
function Start-Warsha {
    # Without a program: only such a window keeps its place.
    $process = Start-Process $program -PassThru
    $null = $process.Handle
    foreach ($wait in 1..100) {
        Start-Sleep -Milliseconds 200
        $process.Refresh()
        if ($process.HasExited) { throw "The program ended with code $($process.ExitCode)." }
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) { break }
    }
    Start-Sleep -Seconds 4
    $process.Refresh()
    $process
}
function Stop-Warsha($process) {
    $null = $process.CloseMainWindow()
    # A shell runs, so it asks.
    Start-Sleep -Seconds 2
    [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    if (-not $process.WaitForExit(10000)) { Stop-Process -Id $process.Id; throw 'The window did not close.' }
    if ($process.ExitCode -ne 0) { throw "The program ended with code $($process.ExitCode)." }
}
function Get-Place($process) {
    $rect = New-Object Place.Native+Rect
    $null = [Place.Native]::GetWindowRect($process.MainWindowHandle, [ref]$rect)
    $rect.Left, $rect.Top, ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
}
function Test-Same([string]$What, $Before, $After) {
    Write-Output "${What}: $Before, then $After"
    foreach ($n in 0..3) { if ([Math]::Abs($Before[$n] - $After[$n]) -gt 2) { throw "$What moved." } }
}

$process = Start-Warsha
$null = [Place.Native]::SetWindowPos($process.MainWindowHandle, [IntPtr]::Zero, 90, 70, 700, 500, 0x14)
$moved = Get-Place $process
if ($moved[0] -ne 90 -or $moved[2] -ne 700) { throw "The window is at $moved." }
Stop-Warsha $process

$process = Start-Warsha
Test-Same 'The moved window' $moved (Get-Place $process)
$null = [Place.Native]::ShowWindow($process.MainWindowHandle, 3)
Start-Sleep -Seconds 2
$null = [Place.Native]::ShowWindow($process.MainWindowHandle, 6)
Start-Sleep -Seconds 2
# Keys do not reach the question of a minimized window.
Stop-Process -Id $process.Id -Force
$process.WaitForExit()

$process = Start-Warsha
if (-not [Place.Native]::IsZoomed($process.MainWindowHandle)) { throw 'The window is not maximized any more.' }
$null = [Place.Native]::ShowWindow($process.MainWindowHandle, 9)
Start-Sleep -Seconds 2
Test-Same 'The window behind the maximized one' $moved (Get-Place $process)
Stop-Warsha $process

$saved = Get-Content $file -Raw | ConvertFrom-Json
$saved.windows[0].place.screen = 'gone'
$saved.windows[0].place.left = 5000
[IO.File]::WriteAllText($file, ($saved | ConvertTo-Json -Depth 20))
$process = Start-Warsha
$place = Get-Place $process
Write-Output "Without its screen: $place"
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
if ($place[0] -lt $screen.Left -or $place[0] + $place[2] -gt $screen.Right -or [Math]::Abs($place[2] - 700) -gt 2) { throw 'The window is not on the screen that is left.' }
Stop-Warsha $process
Remove-Item "$file*"
