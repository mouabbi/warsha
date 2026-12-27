# Measures the release program: size, start, memory, idle use, printing and typing. The results
# go to a new folder in target/bench as JSON and as a table. Leave the keyboard and mouse alone
# while it runs: it types into its own window, and stops when another one is in front then.
# Only numbers of the reference laptop count for the limits P1 to P10.
# From the download of a CI run, unblock the zip in its Properties before you unpack it. Then:
#   powershell -ExecutionPolicy Bypass -File scripts\bench.ps1
param([int]$Megabytes = 100, [int]$Runs = 5, [int]$IdleSeconds = 60)
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
$print = (Resolve-Path (Join-Path $PSScriptRoot 'print.ps1')).Path
$folder = Join-Path $PSScriptRoot "../target/bench/$((Get-Date).ToString('yyyy-MM-dd-HHmmss'))"
$folder = (New-Item -ItemType Directory $folder).FullName
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace Bench -Name Native -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern System.IntPtr OpenThread(uint access, bool inherit, int id);
[DllImport("kernel32.dll")] public static extern bool CloseHandle(System.IntPtr handle);
[DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
public static extern int GetThreadDescription(System.IntPtr thread, out System.IntPtr text);
[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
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
    $script:running = $process
    Wait-File $file 60
    [pscustomobject]@{ Process = $process; File = $file; First = Get-Content -Raw $file | ConvertFrom-Json }
}

# Types only while our window is in front. The keys could reach any other program otherwise.
function Send-Keys($started, [string]$Keys) {
    $started.Process.Refresh()
    $window = $started.Process.MainWindowHandle
    if ($window -eq [IntPtr]::Zero -or [Bench.Native]::GetForegroundWindow() -ne $window) {
        throw 'Another window came to the front. Nothing was typed there. Start again and leave the PC alone.'
    }
    [System.Windows.Forms.SendKeys]::SendWait($Keys)
}

function Read-Time([string]$File) {
    $text = Get-Content -Raw $File
    if ($text -notmatch '^\d+$') { throw "Printing failed, see $File." }
    [int]$text
}

function Save-Results {
    $results | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $folder 'results.json')
    $table = @('| Measure | Result |', '|---|---|')
    foreach ($name in $results.Keys) {
        $value = $results[$name]
        if ($name -eq 'idle_threads') { $value = ($value | ForEach-Object { "$($_.name): $($_.ms) ms" }) -join '; ' }
        $table += "| $name | $value |"
    }
    $table | Set-Content -Encoding UTF8 (Join-Path $folder 'results.md')
    $table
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
    complete = 'no: stopped'
    date = (Get-Date).ToString('yyyy-MM-dd HH:mm')
    computer = $(if ($env:GITHUB_ACTIONS) { 'GitHub, says nothing about P1 to P10' } else { 'only the reference laptop counts for P1 to P10' })
    windows = [Environment]::OSVersion.Version.ToString()
    processor = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
    size_mb = [Math]::Round((Get-Item $program).Length / 1e6, 1)
}

$running = $null
try {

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
# Of warsha.exe alone. The console host and the shell come on top.
$results.private_mb = [Math]::Round($process.PrivateMemorySize64 / 1e6, 1)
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
Start-Sleep -Milliseconds 500
$letters = ('the quick brown fox jumps over it' * 2).ToCharArray()
foreach ($letter in $letters) {
    Send-Keys $started ([string]$letter)
    Start-Sleep -Milliseconds 60
}
Remove-Item $started.File
Send-Keys $started '^c'
Send-Keys $started 'exit~'
Wait-File $started.File 20
$keys = (Get-Content -Raw $started.File | ConvertFrom-Json).keys_ms
$results.typed_keys = @($keys).Count
if (@($keys).Count -lt 0.8 * $letters.Count) { throw "Only $(@($keys).Count) of $($letters.Count) keys were measured." }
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
    Read-Time $note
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
        Read-Time $note
    }
    $results.windows_terminal_print_ms = Median $theirs
} else {
    $results.windows_terminal_print_ms = 'not installed'
}
    $results.complete = 'yes'
} catch {
    $results.complete = "no: $_"
    throw
} finally {
    # Also after an error: what was measured stays, and Warsha does not keep running. A window of
    # Windows Terminal can stay.
    try { Save-Results }
    finally {
        if ($running -and -not $running.HasExited) { Stop-Process -Id $running.Id -ErrorAction Ignore }
        Remove-Item (Join-Path $folder 'big.txt') -ErrorAction Ignore
    }
}
