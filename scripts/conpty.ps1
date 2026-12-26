# Puts Microsoft's console host beside our programs: conpty.dll and OpenConsole.exe (MIT License).
# The version is fixed. To update it, change the version and the SHA-256 together.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$version = '1.25.261218001'
$hash = '86e2d70f26646b6d717471d31d3c66651de9c2d96fd3e893a798e1682c9054ed'
$files = @{
    'conpty.dll'      = 'runtimes/win-x64/native/conpty.dll'
    'OpenConsole.exe' = 'build/native/runtimes/x64/OpenConsole.exe'
}
$target = Join-Path $PSScriptRoot '../target'
$store = Join-Path $target "conpty-$version"
if (-not (Test-Path "$store/OpenConsole.exe")) {
    New-Item -ItemType Directory -Force $store | Out-Null
    $package = Join-Path $store 'package.zip'
    $name = 'microsoft.windows.console.conpty'
    Invoke-WebRequest -UseBasicParsing -OutFile $package `
        "https://api.nuget.org/v3-flatcontainer/$name/$version/$name.$version.nupkg"
    # Not with Get-FileHash, which is missing when PowerShell 7 starts this older one.
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $bytes = [System.IO.File]::ReadAllBytes($package)
    $found = [System.BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-', '')
    if ($found -ne $hash) { Remove-Item $package; throw "The console package has another SHA-256: $found" }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [System.IO.Compression.ZipFile]::OpenRead($package)
    try {
        foreach ($file in $files.GetEnumerator()) {
            $entry = $zip.GetEntry($file.Value)
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, "$store/$($file.Key)", $true)
        }
    } finally { $zip.Dispose() }
}
# The programs, and the tests, which Cargo puts into `deps`.
foreach ($folder in 'debug', 'debug/deps', 'release') {
    $folder = Join-Path $target $folder
    New-Item -ItemType Directory -Force $folder | Out-Null
    Copy-Item "$store/conpty.dll", "$store/OpenConsole.exe" $folder
}
