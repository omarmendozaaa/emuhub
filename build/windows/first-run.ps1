# Goes through EmuHub's first run on a real Windows, with the emulators and
# the rooms' programs downloaded for real: finds three games, prepares their
# consoles, plays each and opens a room.
#   first-run.ps1 emuhub.exe [folder for the pictures]
param([string]$Exe, [string]$Out = "first-run")
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

# Each fills the screen with a colour and does nothing else.
$games = [ordered]@{
    "Aldea.nes"  = "H4sIAAAAAAACA+3EoQ2DQABA0bsKQFYhUJfUdgcUrsGwDEvcAsi624Ix2KUCAqIbVDR57yd/HKYuxvA1b+99ed7S/XOt9LlKJZxrc51Kk2N6PdYAAAAAAAAAAAAAAAAAAAAA/MZ6BQAAAAAAAAD8vQNnfw/9EGAAAA=="
    "Bosque.sfc" = "H4sIAAAAAAACA+3LsQnCUABF0WdhLU5gvpsYCNgIInxwFMssEFwgvfzlHEHUwtY+cE5xiwfvNqdv9yllLqXtpn1p+WbzWcZXAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAGAZhlM91r47X+rQH7qfrLNKHs/r9u95TN6l/hdhAIAAAA=="
    "Cometa.gba" = "H4sIAAAAAAACA9NjYHjFMIiBq2+oR6iTQkBQqKsTRGQaQvItAwMj84LHDAIg3PCUVWXBY3kDINug6em///8Htb8GCwAAiBu/kQACAAA="
}
$dir = "$env:USERPROFILE\Juegos"
New-Item -ItemType Directory -Force $dir | Out-Null
foreach ($g in $games.GetEnumerator()) {
    $z = New-Object IO.Compression.GZipStream (New-Object IO.MemoryStream (, [Convert]::FromBase64String($g.Value))), ([IO.Compression.CompressionMode]::Decompress)
    $f = [IO.File]::Create("$dir\$($g.Key)")
    $z.CopyTo($f); $f.Close()
}

function Keys([string[]]$keys) {
    foreach ($k in $keys) { [System.Windows.Forms.SendKeys]::SendWait("{$k}"); Start-Sleep -Milliseconds 500 }
}
function Shot([string]$name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $bmp.Save("$Out\$name.png")
    $c = $bmp.GetPixel($b.Width / 2, $b.Height * 0.8)
    Write-Host "${name}: $($c.R),$($c.G),$($c.B)"
    $c
}
$packages = "$env:LOCALAPPDATA\emuhub\packages"
function Wait-For([scriptblock]$done, [int]$seconds, [string]$what) {
    foreach ($i in 1..($seconds * 2)) { if (& $done) { return }; Start-Sleep -Milliseconds 500 }
    $null = Shot "error"
    Get-Content "$env:APPDATA\emuhub\emuhub.log" -ErrorAction SilentlyContinue
    throw "Too long: $what"
}

$p = Start-Process $Exe -PassThru
Start-Sleep 8
$null = Shot "1-inicio"
# My games, the folder "Juegos", this one.
Keys ENTER, DOWN, ENTER
$null = Shot "2-carpeta"
Keys ENTER
Start-Sleep 2
$null = Shot "3-encontrados"
Keys ENTER
Start-Sleep 1
$null = Shot "4-preparando"
Wait-For { (Test-Path "$packages\mesen.json") -and (Test-Path "$packages\snes9x.json") -and (Test-Path "$packages\mgba.json") } 240 "installing the emulators"
Start-Sleep 2
$null = Shot "5-listo"
Keys ENTER
Start-Sleep 1
$null = Shot "6-juegos"

$bad = @()
foreach ($e in @("Mesen", @("ENTER")), @("snes9x-x64", @("RIGHT", "ENTER")), @("mGBA", @("RIGHT", "RIGHT", "ENTER"))) {
    Keys $e[1]
    Start-Sleep 12
    $c = Shot "7-$($e[0])"
    $g = Get-Process $e[0] -ErrorAction SilentlyContinue
    # Reds: the games' own colour, and nothing of Windows or EmuHub.
    if (-not $g) { $bad += "$($e[0]) is not open" } elseif ($c.R -lt 150 -or $c.G -gt 90 -or $c.B -gt 90) { $bad += "$($e[0]) does not show the game" }
    $g | Stop-Process -Force
    Start-Sleep 4
}

# Down to the buttons, playing with friends, opening a room.
Keys DOWN, RIGHT, RIGHT, ENTER, ENTER
$null = Shot "8-primera-sala"
Keys ENTER
Wait-For { Get-Process sunshine -ErrorAction SilentlyContinue } 180 "opening a room"
# Without a graphics card it takes its time to find out how to share.
$log = "$env:LOCALAPPDATA\emuhub\remote\host\sunshine.out"
Wait-For { (Test-Path $log) -and (Select-String -Quiet "Configuration UI available" $log) } 90 "Sunshine getting ready"
Start-Sleep 6
$null = Shot "9-sala"
if (-not (Get-Process sunshine -ErrorAction SilentlyContinue)) { $bad += "Sunshine closed" }
Write-Host "--- log"; Get-Content "$env:APPDATA\emuhub\emuhub.log" -ErrorAction SilentlyContinue
if ($p.HasExited) { $bad += "EmuHub closed by itself" } else { Stop-Process $p }
Stop-Process -Name sunshine -Force -ErrorAction SilentlyContinue
if ($bad) { throw ($bad -join "; ") }
Write-Host "Everything opened"
