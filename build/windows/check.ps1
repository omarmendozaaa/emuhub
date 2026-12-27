# Opens EmuHub on a real Windows and fails unless its window stays open.
#   check.ps1 EmuHub-windows-x64.exe [folder for the picture and the logs]
param([string]$Exe, [string]$Out = "check")
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$env:RUST_BACKTRACE = "1"
$since = Get-Date
$p = Start-Process $Exe -PassThru -RedirectStandardError "$Out\stderr.txt" -RedirectStandardOutput "$Out\stdout.txt"
$null = $p.Handle # Without it there is no exit code later.
$title = ""
foreach ($i in 1..40) {
    Start-Sleep -Milliseconds 500
    $p.Refresh()
    if ($p.HasExited) { break }
    if ($p.MainWindowTitle) { $title = $p.MainWindowTitle }
}
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
[System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
$bmp.Save("$Out\screen.png")
# A window that draws nothing is all of one colour.
$colors = @{}
foreach ($x in 0..63) { foreach ($y in 0..39) { $colors[$bmp.GetPixel(($x + .5) * $b.Width / 64, ($y + .5) * $b.Height / 40).ToArgb()] = 1 } }
Write-Host "screen: $($b.Width)x$($b.Height), $($colors.Count) colours"
Write-Host "--- stderr"; Get-Content "$Out\stderr.txt"
Write-Host "--- log"; Get-Content "$env:APPDATA\emuhub\emuhub.log" -ErrorAction SilentlyContinue
Write-Host "--- events"
Get-WinEvent -FilterHashtable @{ LogName = "Application"; StartTime = $since } -ErrorAction SilentlyContinue |
    Where-Object { $_.Message -match "emuhub" } | ForEach-Object { $_.Message }
if ($p.HasExited) { throw "EmuHub closed by itself: exit code $('0x{0:X8}' -f $p.ExitCode)" }
Stop-Process $p
if ($title -ne "EmuHub") { throw "EmuHub is running but has no window (title '$title')" }
Write-Host "EmuHub is open"
