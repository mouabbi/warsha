# Runs inside a terminal: prints a file and notes how long that took.
param([string]$File, [string]$Result)
$time = [System.Diagnostics.Stopwatch]::StartNew()
cmd.exe /d /c type $File
[System.IO.File]::WriteAllText("$Result.draft", "$($time.ElapsedMilliseconds)")
Move-Item "$Result.draft" $Result
