# Runs inside a terminal: prints a file and notes how long that took, until the program has written
# everything. The last picture can come a little later.
param([string]$File, [string]$Result)
# `cmd` would read signs such as `&` in the path as commands.
Set-Location -LiteralPath (Split-Path $File)
$name = Split-Path -Leaf $File
$time = [System.Diagnostics.Stopwatch]::StartNew()
cmd.exe /d /c type $name
$text = if ($LASTEXITCODE -eq 0) { "$($time.ElapsedMilliseconds)" } else { 'failed' }
[System.IO.File]::WriteAllText("$Result.draft", $text)
Move-Item -LiteralPath "$Result.draft" $Result
