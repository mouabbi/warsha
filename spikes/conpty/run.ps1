# Runs the test with the console host of Windows and with Microsoft's newer one, and writes a table.
$ErrorActionPreference = 'Stop'
$program = Join-Path $PSScriptRoot 'target/release/conpty-probe.exe'
$newer = Join-Path $PSScriptRoot '../../target/release'
$results = @{}
foreach ($host_ in 'windows', 'newer') {
    $folder = Join-Path $PSScriptRoot "target/$host_"
    Remove-Item -Recurse -Force $folder -ErrorAction Ignore
    $null = New-Item -ItemType Directory $folder
    Copy-Item $program $folder
    if ($host_ -eq 'newer') { Copy-Item "$newer/conpty.dll", "$newer/OpenConsole.exe" $folder }
    $lines = & cmd /c "`"$folder\conpty-probe.exe`" 2>`"$folder\seen.txt`""
    Get-Content "$folder\seen.txt" | Write-Host
    if ($LASTEXITCODE -ne 0) { throw "The test with the host '$host_' failed." }
    $results[$host_] = [ordered]@{}
    foreach ($line in $lines) { $name, $value = $line -split '=(?=yes$|no$)'; $results[$host_][$name] = $value }
}
$table = @("Windows $([Environment]::OSVersion.Version)", '', '| Passes through | Host of Windows | Newer host |', '|---|---|---|')
$table += $results.windows.Keys | ForEach-Object { "| $_ | $($results.windows[$_]) | $($results.newer[$_]) |" }
$table | Set-Content (Join-Path $PSScriptRoot 'target/results.md')
$table
