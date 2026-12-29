# The panel with the changes of a repository shows added lines in green and removed ones in red, and
# the keys go back to the terminal after it. Needs a desktop, and replaces what this user had open,
# so it is for GitHub's machines.
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path (Join-Path $PSScriptRoot '../target/release/warsha.exe')).Path
Remove-Item (Join-Path $env:APPDATA 'Warsha/workspaces/open.json*') -ErrorAction Ignore
Remove-Item (Join-Path $env:APPDATA 'Warsha/settings.json*') -ErrorAction Ignore
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Changes -Name Native -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
'@
$here = (Get-Location).Path
$folder = 'C:\project'
$there = 'C:\project-there'
Remove-Item $there -Recurse -Force -ErrorAction Ignore
Remove-Item $folder -Recurse -Force -ErrorAction Ignore
$null = New-Item -ItemType Directory "$folder\src"
$git = { git -C $folder -c user.name=test -c user.email=test@example.com -c core.autocrlf=false @args; if ($LASTEXITCODE) { throw "git $args" } }
$lines = 1..40 | ForEach-Object { "let line_$_ = $_;" }
[IO.File]::WriteAllLines("$folder\src\main.rs", $lines)
[IO.File]::WriteAllText("$folder\old.txt", "This goes.`n")
& $git init --quiet --initial-branch main
& $git config user.name test
& $git config user.email test@example.com
& $git add .
& $git commit --quiet --message first
$lines[9] = 'let changed = "by an agent";'
$lines[10] = 'let one_more = true;'
[IO.File]::WriteAllLines("$folder\src\main.rs", $lines)
[IO.File]::WriteAllText("$folder\notes.md", "# Notes`n`nThis file is new.`n")
Remove-Item "$folder\old.txt"

function Send([string]$Keys, [int]$Seconds) {
    [System.Windows.Forms.SendKeys]::SendWait($Keys)
    Start-Sleep -Seconds $Seconds
}
# Saves a picture, and counts the greenish and the reddish points at the right half of the window.
function Get-Colors([string]$Name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save((Join-Path $here $Name), [System.Drawing.Imaging.ImageFormat]::Png)
    $green = 0; $red = 0
    for ($x = [int](($rect.Left + $rect.Right) / 2); $x -lt $rect.Right - 100; $x += 6) {
        for ($y = $rect.Top + 120; $y -lt $rect.Bottom - 150; $y += 3) {
            $color = $image.GetPixel($x, $y)
            if ($color.G -gt $color.R + 12 -and $color.G -gt $color.B + 6) { $green++ }
            if ($color.R -gt $color.G + 12 -and $color.R -gt $color.B + 6) { $red++ }
        }
    }
    $graphics.Dispose(); $image.Dispose()
    @($green, $red)
}

$process = Start-Process $program -PassThru
$null = $process.Handle
Start-Sleep -Seconds 7
$process.Refresh()
if ([Changes.Native]::GetForegroundWindow() -ne $process.MainWindowHandle) { throw 'The window is not in front.' }
$rect = New-Object Changes.Native+Rect
$null = [Changes.Native]::GetWindowRect($process.MainWindowHandle, [ref]$rect)
Send "cls; cd $folder~" 3
$before = Get-Colors 'screenshot-project.png'
Send '^+g' 5
# old.txt, src/main.rs and then the new notes.md.
$seen = foreach ($n in 1..3) {
    , (Get-Colors "screenshot-changes-$n.png")
    Send '{DOWN}' 3
}
# The changed file again, in the whole window and in two columns, which start behind the 320 of the files.
Send '{UP}' 2
Send 'f' 2
$large = Get-Colors 'screenshot-changes-large.png'
# Near the right side of the window, where the smaller panel does not reach, it has the colour that it
# has below the lines.
$picture = New-Object System.Drawing.Bitmap (Join-Path $here 'screenshot-changes-large.png')
$side = $picture.GetPixel($rect.Right - 22, $rect.Top + 400)
$inside = $picture.GetPixel($rect.Left + 500, $rect.Top + 560)
# Behind the removed and the added lines, right of their text.
$removed = $picture.GetPixel($rect.Right - 60, $rect.Top + 182)
$added = $picture.GetPixel($rect.Right - 60, $rect.Top + 220)
$picture.Dispose()
Send 's' 2
$null = Get-Colors 'screenshot-changes-beside.png'
$picture = New-Object System.Drawing.Bitmap (Join-Path $here 'screenshot-changes-beside.png')
$middle = [int]((355 + $rect.Right - $rect.Left - 27) / 2)
# Exactly these colours: letters have edges of all colours.
$points = foreach ($part in @(360, ($middle - 10)), @(($middle + 10), ($rect.Right - $rect.Left - 30))) {
    foreach ($color in $added, $removed) {
        $count = 0
        for ($x = $rect.Left + $part[0]; $x -lt $rect.Left + $part[1]; $x += 3) {
            for ($y = $rect.Top + 100; $y -lt $rect.Bottom - 60; $y += 3) {
                if ($picture.GetPixel($x, $y) -eq $color) { $count++ }
            }
        }
        $count
    }
}
$picture.Dispose()
# All but the last file, with a message of letters that are keys in the panel.
Send '{DOWN}' 1
Send ' ' 1
Send 'c' 1
Send 'fix the sad facts' 2
# A file that comes later is seen without a key, above the one that is chosen, and is not in the commit
# until Space takes it in.
[IO.File]::WriteAllText("$folder\late.txt", "x`n")
Start-Sleep -Seconds 10
$null = Get-Colors 'screenshot-late.png'
Send '{TAB}' 1
Send '{UP}' 1
Send ' ' 1
Send 'c' 1
$null = Get-Colors 'screenshot-commit.png'
Send '~' 6
$null = Get-Colors 'screenshot-committed.png'
$subject = & $git log -1 '--format=%s'
$left = @(& $git status --porcelain) -join '; '
# To another repository on this disk. The branch is not there yet.
git init --quiet --bare $there
& $git remote add origin $there
Send 'p' 6
$null = Get-Colors 'screenshot-pushed.png'
$pushed = git -C $there log -1 '--format=%s' main
Send '{ESC}' 1
$after = Join-Path $here 'after.txt'
Remove-Item $after -ErrorAction Ignore
Send "Set-Content $after back~" 3
$process.Refresh()
if ($process.HasExited) { throw 'The program ended.' }
Stop-Process -Id $process.Id -Force
$back = Get-Content $after -ErrorAction Ignore
Remove-Item $after -ErrorAction Ignore
Remove-Item $folder, $there -Recurse -Force
$shown = ($seen | ForEach-Object { "$($_[0]) green, $($_[1]) red" }) -join '; '
Write-Output "Before: $($before[0]) green, $($before[1]) red. Then: $shown."
$has = { param($Color, $Than) @($seen | Where-Object { $_[$Color] -gt $before[$Color] + 50 -and $_[$Than] -le $before[$Than] + 50 }).Count }
$both = @($seen | Where-Object { $_[0] -gt $before[0] + 50 -and $_[1] -gt $before[1] + 50 }).Count
if ((& $has 0 1) -ne 1 -or (& $has 1 0) -ne 1 -or $both -ne 1) { throw 'Not one new, one deleted and one changed file.' }
Write-Output "Large: $($large[0]) green, $($large[1]) red. Old: $($points[0]) green, $($points[1]) red. New: $($points[2]) green, $($points[3]) red."
if ($side -ne $inside) { throw "The panel is not large: $side at the side, $inside in it." }
if ($large[0] -le 50 -or $large[1] -le 50) { throw 'The large panel does not show the changed lines.' }
if ($points[0] -or $points[1] -lt 200 -or $points[2] -lt 200 -or $points[3]) { throw 'The lines are not side by side.' }
if ($subject -cne 'fix the sad facts' -or $left -cne '?? notes.md') { throw "The last commit is '$subject', and left is '$left'." }
if ($pushed -cne 'fix the sad facts') { throw "The last commit in the other repository is '$pushed'." }
if ($back -cne 'back') { throw 'The keys did not go back to the terminal.' }
Write-Output 'The panel showed a new, a deleted and a changed file, followed a new file, made a commit, and pushed it.'
