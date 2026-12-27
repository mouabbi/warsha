# Answers what a machine can answer about risk R6: a web page beside GPUI, with DirectComposition on
# and off. It writes a table. An answer `no` is a result, so only a test that could not run fails.
# It types and clicks: do not use the computer for about a minute.
param([string]$Out = (Join-Path $PSScriptRoot 'webview'))
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot 'target/release/webview-probe.exe')).Path
$Out = (New-Item -ItemType Directory -Force $Out).FullName
$runtime = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$version = 'HKLM:\SOFTWARE\WOW6432Node', 'HKLM:\SOFTWARE', 'HKCU:\Software' |
    ForEach-Object { (Get-ItemProperty "$_\$runtime" -ErrorAction Ignore).pv } | Select-Object -First 1
if (-not $version) { throw 'The WebView2 runtime is not installed.' }
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Probe -Name Native -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[StructLayout(LayoutKind.Sequential)] public struct Spot { public int X, Y; }
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Spot spot);
[DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr window, uint kind);
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Spot spot);
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr window, int x, int y, int width, int height, bool draw);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
'@
$null = [Probe.Native]::SetProcessDPIAware()
$names = @{ '204080' = 'pane'; 'C04020' = 'page'; '20C040' = 'menu' }

# A place in the window: a part of its width, and pixels from the top.
function Get-Spot([double]$Across, [int]$Down) {
    $rect = New-Object Probe.Native+Rect
    $null = [Probe.Native]::GetClientRect($script:window, [ref]$rect)
    $spot = New-Object Probe.Native+Spot
    $spot.X = [int]($rect.Right * $Across); $spot.Y = $Down
    $null = [Probe.Native]::ClientToScreen($script:window, [ref]$spot)
    $spot
}
function Get-Shown([double]$Across, [int]$Down) {
    $spot = Get-Spot $Across $Down
    $image = New-Object System.Drawing.Bitmap 1, 1
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($spot.X, $spot.Y, 0, 0, $image.Size)
    $color = '{0:X6}' -f ($image.GetPixel(0, 0).ToArgb() -band 0xFFFFFF)
    $graphics.Dispose(); $image.Dispose()
    if ($names[$color]) { $names[$color] } else { "#$color" }
}
# Only our window: the rest of the screen is nobody's business.
function Save-Picture([string]$Name) {
    $area = New-Object Probe.Native+Rect
    $null = [Probe.Native]::GetWindowRect($script:window, [ref]$area)
    $image = New-Object System.Drawing.Bitmap ($area.Right - $area.Left), ($area.Bottom - $area.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Left, $area.Top, 0, 0, $image.Size)
    $image.Save((Join-Path $Out "$Name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose(); $image.Dispose()
}
function Assert-Front {
    if ([Probe.Native]::GetForegroundWindow() -ne $script:window) { throw 'Another window is in front.' }
}
function Click-At([double]$Across) {
    Assert-Front
    $spot = Get-Spot $Across 300
    # 2: the window that a page or a button belongs to.
    $under = [Probe.Native]::GetAncestor([Probe.Native]::WindowFromPoint($spot), 2)
    if ($under -ne $script:window) { throw 'Another window covers the test window.' }
    $null = [Probe.Native]::SetCursorPos($spot.X, $spot.Y)
    [Probe.Native]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
    [Probe.Native]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Seconds 1
}
# Types a key and says which side noticed it.
function Send-Key([string]$Keys, [string]$Name) {
    Assert-Front
    $before = @(Get-Content $script:log).Count
    [System.Windows.Forms.SendKeys]::SendWait($Keys)
    Start-Sleep -Seconds 1
    $new = @(Get-Content $script:log | Select-Object -Skip $before)
    $who = @('app', 'page' | Where-Object { $new -contains "$_ key $Name" })
    if ($who) { $who -join ' and ' } else { 'nobody' }
}
# The processes of the page: only those that use our own data folder.
function Get-Browser([string]$Data) {
    @(Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" |
        Where-Object { $_.CommandLine -and $_.CommandLine.Contains($Data) } |
        ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction Ignore })
}
function Get-Megabytes($Processes) {
    [Math]::Round(($Processes | Measure-Object PrivateMemorySize64 -Sum).Sum / 1e6, 1)
}

function Measure-Mode([string]$Mode) {
    $result = [ordered]@{}
    $data = Join-Path $Out "data-$Mode"
    $script:log = Join-Path $Out "$Mode.txt"
    Remove-Item $script:log, $data -Recurse -Force -ErrorAction Ignore
    $env:PROBE_LOG = $script:log; $env:PROBE_DATA = $data
    $env:GPUI_DISABLE_DIRECT_COMPOSITION = if ($Mode -eq 'off') { '1' } else { '' }
    $process = Start-Process $program -PassThru -RedirectStandardError (Join-Path $Out "$Mode-errors.txt")
    $null = $process.Handle
    try {
        foreach ($wait in 1..60) {
            Start-Sleep -Milliseconds 500
            if ($process.HasExited -or ((Get-Content $script:log -ErrorAction Ignore) -contains 'page ready')) { break }
        }
        if ($process.HasExited) { throw "The program ended with code $($process.ExitCode)." }
        if ((Get-Content $script:log -ErrorAction Ignore) -notcontains 'page ready') { throw 'The page did not start.' }
        Start-Sleep -Seconds 3
        $process.Refresh(); $script:window = $process.MainWindowHandle
        $result['left pane shows'] = Get-Shown 0.25 400
        $result['right pane shows'] = Get-Shown 0.75 400
        Save-Picture "$Mode-start"

        Click-At 0.25; $result['key after a click on the left'] = Send-Key 'a' 'a'
        Click-At 0.75; $result['key after a click on the page'] = Send-Key 'b' 'b'
        $result['F2 while the page has focus'] = Send-Key '{F2}' 'f2'
        if ((Get-Shown 0.4 150) -eq 'menu') { $null = Send-Key '{F2}' 'f2' }
        Click-At 0.25; $result['key after a click back on the left'] = Send-Key 'c' 'c'

        $null = Send-Key '{F2}' 'f2'
        $result['menu over the left pane'] = Get-Shown 0.4 150
        $result['menu over the page'] = Get-Shown 0.6 150
        Save-Picture "$Mode-menu"
        $null = Send-Key '{F2}' 'f2'
        $null = Send-Key '{F3}' 'f3'
        $result['menu while the page is hidden'] = Get-Shown 0.6 150
        Save-Picture "$Mode-hidden"
        $null = Send-Key '{F3}' 'f3'
        $result['page after it was hidden'] = Get-Shown 0.75 150

        $null = [Probe.Native]::MoveWindow($script:window, 60, 60, 600, 440, $true)
        Start-Sleep -Seconds 2
        $rect = New-Object Probe.Native+Rect
        $null = [Probe.Native]::GetClientRect($script:window, [ref]$rect)
        $size = (@(Get-Content $script:log) -like 'page size *')[-1]
        $result['page size after a resize'] = "$($size -replace '^page size ') (window $($rect.Right) x $($rect.Bottom))"
        $result['shown after a resize'] = "$(Get-Shown 0.25 350), $(Get-Shown 0.75 350)"
        Save-Picture "$Mode-small"

        $process.Refresh()
        $browser = Get-Browser $data
        $result['app, private MB'] = Get-Megabytes $process
        $result['page, private MB'] = "$(Get-Megabytes $browser) in $($browser.Count) processes"
        $null = $process.CloseMainWindow()
        $ended = $process.WaitForExit(10000)
        $result['end'] = if ($ended) { "code $($process.ExitCode)" } else { 'did not close' }
        Start-Sleep -Seconds 5
        $result['page processes left'] = (Get-Browser $data).Count
    } finally {
        if (-not $process.HasExited) { Stop-Process -Id $process.Id -ErrorAction Ignore }
        Get-Content (Join-Path $Out "$Mode-errors.txt") -ErrorAction Ignore | Write-Host
    }
    $result
}

$used = 'PROBE_LOG', 'PROBE_DATA', 'GPUI_DISABLE_DIRECT_COMPOSITION'
$before = @{}
foreach ($name in $used) { $before[$name] = [Environment]::GetEnvironmentVariable($name) }
try {
    $on = Measure-Mode 'on'
    $off = Measure-Mode 'off'
} finally {
    # They would change what is started later in the same PowerShell.
    foreach ($name in $used) { [Environment]::SetEnvironmentVariable($name, $before[$name]) }
}
$table = @("WebView2 $version", '', '| DirectComposition | on | off |', '|---|---|---|')
$table += $on.Keys | ForEach-Object { "| $_ | $($on[$_]) | $($off[$_]) |" }
$table | Set-Content (Join-Path $Out 'results.md')
$table
