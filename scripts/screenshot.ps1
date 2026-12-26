# Starts the release program with the demo, types a command, takes a picture of the screen and ends
# the program. GitHub runners have a desktop without a person. The picture is for a person to look
# at; the script itself checks the window, its background and that nothing ended early.
param([string]$Out = 'screenshot.png', [int]$Seconds = 6)
$ErrorActionPreference = 'Stop'
$program = Join-Path $PSScriptRoot '../target/release/warsha.exe'
$demo = (Resolve-Path (Join-Path $PSScriptRoot 'demo.ps1')).Path
$arguments = 'powershell.exe', '-NoLogo', '-NoProfile', '-NoExit', '-ExecutionPolicy', 'Bypass', '-File', $demo
$process = Start-Process -FilePath $program -ArgumentList $arguments -PassThru -RedirectStandardError 'warsha-errors.txt'
Start-Sleep -Seconds $Seconds
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
[System.Windows.Forms.Clipboard]::SetText('pasted')
# Text, Tab (completes to Get-Help), and Ctrl+C, which ends the sleep. SendKeys wants `{(}` for `(`.
foreach ($keys in 'echo "typed ${(}6*7{)}"~', 'Get-Hel{TAB}', '^c', 'sleep 60~', '^c', 'echo ', '^v', '~') {
    [System.Windows.Forms.SendKeys]::SendWait($keys)
    Start-Sleep -Seconds 3
}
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
foreach ($x in 0..99) { foreach ($y in 0..69) { $colors[$image.GetPixel($x * 10, $y * 10).ToArgb()] = $true } }
$graphics.Dispose(); $image.Dispose()
[System.Windows.Forms.SendKeys]::SendWait('%{F4}')
if (-not $process.WaitForExit(10000)) {
    Stop-Process -Id $process.Id
    throw 'Alt+F4 did not close the program.'
}
Write-Output "Window '$title' on a screen of $($area.Width) x $($area.Height), $($colors.Count) colours."
if (-not $title) { throw 'The program runs, but has no window.' }
if ($colors.Count -lt 20) { throw 'The window is empty.' }
