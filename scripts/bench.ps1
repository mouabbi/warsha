# Measures the release program: size, start, memory, idle use, printing and typing. The results
# go to target/bench as JSON and as a table. Leave the keyboard and mouse alone while it runs.
# Only numbers of the reference laptop count for the limits P1 to P10.
param([int]$Megabytes = 100, [int]$Runs = 5, [int]$IdleSeconds = 60)
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
$print = (Resolve-Path (Join-Path $PSScriptRoot 'print.ps1')).Path
$folder = Join-Path $PSScriptRoot '../target/bench'
if (Test-Path $folder) { Remove-Item -Recurse $folder }
$folder = (New-Item -ItemType Directory $folder).FullName
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace Bench -Name Native -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern System.IntPtr OpenThread(uint access, bool inherit, int id);
[DllImport("kernel32.dll")] public static extern bool CloseHandle(System.IntPtr handle);
[DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
public static extern int GetThreadDescription(System.IntPtr thread, out System.IntPtr text);
'@

function Median($numbers) {
    $sorted = @($numbers | Sort-Object)
    if ($sorted.Count -eq 0) { return $null }
    $middle = [int][Math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$middle] } else { ($sorted[$middle - 1] + $sorted[$middle]) / 2 }
}

function Wait-File([string]$File, [int]$Seconds) {
    $end = (Get-Date).AddSeconds($Seconds)
    while (-not (Test-Path $File)) {
        if ((Get-Date) -gt $end) { throw "$File did not appear within $Seconds s." }
        Start-Sleep -Milliseconds 50
    }
}

function Start-Warsha([string]$Name, [string[]]$Arguments) {
    $file = Join-Path $folder "$Name.json"
    $env:WARSHA_MEASURE = $file
    try { $process = Start-Process $program -ArgumentList $Arguments -PassThru }
    finally { Remove-Item Env:WARSHA_MEASURE }
    Wait-File $file 60
    [pscustomobject]@{ Process = $process; File = $file; First = Get-Content -Raw $file | ConvertFrom-Json }
}

function Stop-Warsha($started) {
    if (-not $started.Process.HasExited) { Stop-Process -Id $started.Process.Id }
    $started.Process.WaitForExit()
}

# Milliseconds of processor time for each thread, with its name.
function Get-Threads($process) {
    $times = @{}
    $process.Refresh()
    foreach ($thread in $process.Threads) {
        $name = "thread $($thread.Id)"
        $handle = [Bench.Native]::OpenThread(0x0800, $false, $thread.Id)
        if ($handle -ne [IntPtr]::Zero) {
            $text = [IntPtr]::Zero
            if ([Bench.Native]::GetThreadDescription($handle, [ref]$text) -ge 0) {
                $given = [System.Runtime.InteropServices.Marshal]::PtrToStringUni($text)
                if ($given) { $name = "$given ($($thread.Id))" }
            }
            [void][Bench.Native]::CloseHandle($handle)
        }
        try { $times[$name] = $thread.TotalProcessorTime.TotalMilliseconds } catch { }
    }
    $times
}

$results = [ordered]@{
    date = (Get-Date).ToString('yyyy-MM-dd HH:mm')
    windows = [Environment]::OSVersion.Version.ToString()
    processor = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
    size_mb = [Math]::Round((Get-Item $program).Length / 1MB, 1)
}

Write-Host 'Start'
$starts = foreach ($run in 1..($Runs + 1)) {
    $started = Start-Warsha "start-$run" @('cmd.exe', '/d')
    $begin = ([DateTimeOffset]$started.Process.StartTime).ToUnixTimeMilliseconds()
    $started.First.first_picture - $begin
    Stop-Warsha $started
}
$results.first_start_ms = $starts[0]
$results.start_ms = Median $starts[1..$Runs]

Write-Host "Memory, and $IdleSeconds s without any change"
$started = Start-Warsha 'idle' @('cmd.exe', '/d')
$process = $started.Process
Start-Sleep -Seconds 5
$before = Get-Threads $process
$used = $process.TotalProcessorTime
$time = [System.Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Seconds $IdleSeconds
$process.Refresh()
$share = ($process.TotalProcessorTime - $used).TotalMilliseconds / $time.ElapsedMilliseconds
$results.private_mb = [Math]::Round($process.PrivateMemorySize64 / 1MB, 1)
$results.idle_percent = [Math]::Round(100 * $share / [Environment]::ProcessorCount, 3)
$after = Get-Threads $process
$threads = foreach ($name in $after.Keys) {
    $spent = $after[$name] - [double]$before[$name]
    if ($spent -gt 0) { [pscustomobject]@{ name = $name; ms = [Math]::Round($spent, 1) } }
}
$results.idle_threads = @($threads | Sort-Object ms -Descending | Select-Object -First 6)
Stop-Warsha $started

Write-Host 'Typing'
$started = Start-Warsha 'keys' @('cmd.exe', '/d')
Start-Sleep -Seconds 2
[void](New-Object -ComObject WScript.Shell).AppActivate($started.Process.Id)
foreach ($letter in ('the quick brown fox jumps over it' * 2).ToCharArray()) {
    [System.Windows.Forms.SendKeys]::SendWait([string]$letter)
    Start-Sleep -Milliseconds 60
}
Remove-Item $started.File
[System.Windows.Forms.SendKeys]::SendWait('^cexit~')
Wait-File $started.File 20
$keys = (Get-Content -Raw $started.File | ConvertFrom-Json).keys_ms
$results.typed_keys = @($keys).Count
# What the app adds. The time of the shell and the console host is not in it.
$results.key_ms_in_app = Median $keys
$results.slowest_key_ms_in_app = ($keys | Measure-Object -Maximum).Maximum
Stop-Warsha $started

Write-Host "Printing $Megabytes MB"
$big = Join-Path $folder 'big.txt'
$block = (1..1000 | ForEach-Object { "$_ ".PadRight(98, 'abcdefghij klmnopqrst'[$_ % 21]) }) -join "`r`n"
$writer = New-Object System.IO.StreamWriter $big
foreach ($part in 1..($Megabytes * 10)) { $writer.WriteLine($block) }
$writer.Dispose()
$shell = 'powershell.exe', '-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$print`"", "`"$big`""
$waits = @(); $drawings = @()
$ours = foreach ($run in 1..$Runs) {
    $note = Join-Path $folder "print-$run.txt"
    $started = Start-Warsha "print-$run" ($shell + "`"$note`"")
    # The program writes its times again when the shell has ended.
    Remove-Item $started.File
    Wait-File $note 1200
    Wait-File $started.File 60
    $end = Get-Content -Raw $started.File | ConvertFrom-Json
    $waits += $end.longest_wait_ms; $drawings += $end.longest_drawing_ms
    Stop-Warsha $started
    [int](Get-Content $note)
}
$results.print_mb = $Megabytes
$results.print_ms = Median $ours
$results.longest_wait_ms = ($waits | Measure-Object -Maximum).Maximum
$results.longest_drawing_ms = ($drawings | Measure-Object -Maximum).Maximum
if (Get-Command wt.exe -ErrorAction SilentlyContinue) {
    $theirs = foreach ($run in 1..$Runs) {
        $note = Join-Path $folder "windows-terminal-$run.txt"
        Start-Process wt.exe -ArgumentList (@('--window', 'new') + $shell + "`"$note`"")
        Wait-File $note 1200
        Start-Sleep -Seconds 1
        [int](Get-Content $note)
    }
    $results.windows_terminal_print_ms = Median $theirs
}
Remove-Item $big

$results | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $folder 'results.json')
$table = @('| Measure | Result |', '|---|---|')
foreach ($name in $results.Keys) {
    $value = $results[$name]
    if ($name -eq 'idle_threads') { $value = ($value | ForEach-Object { "$($_.name): $($_.ms) ms" }) -join '; ' }
    $table += "| $name | $value |"
}
$table | Set-Content -Encoding UTF8 (Join-Path $folder 'results.md')
$table
