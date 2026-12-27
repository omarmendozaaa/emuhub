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
Add-Type -Namespace Win -Name Api -MemberDefinition '[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r); public struct RECT { public int L, T, R, B; }'
$r = New-Object Win.Api+RECT
$null = [Win.Api]::GetWindowRect($p.MainWindowHandle, [ref]$r)
if ($p.HasExited) { throw "EmuHub closed by itself: exit code $('0x{0:X8}' -f $p.ExitCode)" }
Stop-Process $p
if ($title -ne "EmuHub") { throw "EmuHub is running but has no window (title '$title')" }
Write-Host "window: $($r.L),$($r.T) to $($r.R),$($r.B)"
if ($r.L -lt -16 -or $r.T -lt -16 -or $r.R -gt $b.Width + 16 -or $r.B -gt $b.Height + 16) { throw "The window does not fit the screen" }
if ($colors.Count -lt 20) { throw "The window is empty" }
Write-Host "EmuHub is open"
