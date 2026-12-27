# Reports the size of the release program and fails above limit P1 (SPEC.md, section 3).
$ErrorActionPreference = 'Stop'
$limit = 20 * 1000 * 1000
$file = Get-Item (Join-Path $PSScriptRoot '../target/release/warsha.exe')
$line = 'P1 program file: {0:N0} bytes of {1:N0} allowed ({2:P0})' -f $file.Length, $limit, ($file.Length / $limit)
Write-Output $line
if ($env:GITHUB_STEP_SUMMARY) { Add-Content -Path $env:GITHUB_STEP_SUMMARY -Value $line }
if ($file.Length -gt $limit) { throw 'The program is larger than limit P1.' }

# A new Windows does not have these files, and the program would not start there.
$text = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($file.FullName))
if ($text -match '(?i)(vcruntime|msvcp)\d+(_\w+)?\.dll') { throw "The program needs $($Matches[0])." }
