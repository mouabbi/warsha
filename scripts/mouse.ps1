# Asks for the mouse as `vim` does, and writes what comes for one click into a file. For screenshot.ps1.
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Warsha -Name Input -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern IntPtr GetStdHandle(int which);
[DllImport("kernel32.dll")] public static extern bool GetConsoleMode(IntPtr handle, out uint mode);
[DllImport("kernel32.dll")] public static extern bool SetConsoleMode(IntPtr handle, uint mode);
'@
$handle = [Warsha.Input]::GetStdHandle(-10)
$before = 0
$null = [Warsha.Input]::GetConsoleMode($handle, [ref]$before)
# Keys and mouse come as text, at once and without an echo.
$null = [Warsha.Input]::SetConsoleMode($handle, 0x200)
$escape = [string][char]27
try {
    [Console]::Write("$escape[?1000h$escape[?1006h")
    $stream = [Console]::OpenStandardInput()
    Set-Content "$Out.ready" 'ready'
    $bytes = New-Object byte[] 100
    $text = ''
    # The end of `ESC [ < 0 ; column ; row m`, when the button goes up.
    while ($text -cnotmatch 'm$') { $text += [Text.Encoding]::ASCII.GetString($bytes, 0, $stream.Read($bytes, 0, 100)) }
    Set-Content $Out $text.Replace($escape, 'ESC')
} finally {
    [Console]::Write("$escape[?1006l$escape[?1000l")
    $null = [Warsha.Input]::SetConsoleMode($handle, $before)
}
