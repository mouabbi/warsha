# Starts the release program, takes a picture of the screen and ends the program.
# GitHub runners have a desktop without a person. This shows that the window opens and draws there.
param([string]$Out = 'screenshot.png', [int]$Seconds = 5)
$ErrorActionPreference = 'Stop'
$program = Join-Path $PSScriptRoot '../target/release/warsha.exe'
$process = Start-Process -FilePath $program -PassThru -RedirectStandardError 'warsha-errors.txt'
Start-Sleep -Seconds $Seconds
$process.Refresh()
if ($process.HasExited) {
    Get-Content 'warsha-errors.txt' | Write-Output
    throw "The program ended by itself with code $($process.ExitCode)."
}
$title = $process.MainWindowTitle
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$area = [System.Windows.Forms.SystemInformation]::VirtualScreen
$image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($image)
$graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$image.Save((Join-Path (Get-Location) $Out), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose(); $image.Dispose()
Stop-Process -Id $process.Id
Write-Output "Window '$title' on a screen of $($area.Width) x $($area.Height)."
if (-not $title) { throw 'The program runs, but has no window.' }
