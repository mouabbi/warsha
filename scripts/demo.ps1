# Text for the picture that CI takes: colours, box lines, accents, emoji, Arabic and Chinese.
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$e = [char]27
$text = @(
    "$e[1mWarsha$e[m  $e[3mitalic$e[m  $e[4munderline$e[m  $e[9mstrike$e[m  $e[7minverse$e[m  $e[2mdim$e[m",
    (((30..37 + 90..97 | ForEach-Object { "$e[${_}m##" }) -join '') + "$e[m"),
    (((40..47 + 100..107 | ForEach-Object { "$e[${_}m  " }) -join '') + "$e[m"),
    (((0..63 | ForEach-Object { "$e[48;2;$($_ * 4);80;$(255 - $_ * 4)m " }) -join '') + "$e[m"),
    "\u256d\u2500\u2500\u2500\u2500\u2500\u2500\u252c\u2500\u2500\u2500\u2500\u256e  |12345678|",
    "\u2502 \u6f22\u5b57 \u2502 \u00e9\u00e0\u00fc\u2502  |\u6f22\u5b57\u6f22\u5b57|",
    "\u251c\u2500\u2500\u2500\u2500\u2500\u2500\u253c\u2500\u2500\u2500\u2500\u2524  |\ud83d\udc4d\ud83d\ude80\ud83c\udf89\ud83d\udc4d|",
    "\u2502 \u2588\u2593\u2592\u2591 \u2502 \u2714 \u2717\u2502  |\u0645\u0631\u062d\u0628\u0627 ab|",
    "\u2570\u2500\u2500\u2500\u2500\u2500\u2500\u2534\u2500\u2500\u2500\u2500\u256f  \u280b\u2819\u2839\u2838  => != ->"
)
foreach ($line in $text) { Write-Host ([regex]::Unescape($line.Replace("$e[", 'ESC')).Replace('ESC', "$e[")) }
