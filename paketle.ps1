# Programı derler ve dağıtılacak zip'i yapar. / Builds the program and the zip to hand out.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw 'Derlenemedi / Build failed' }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$room = Join-Path ([IO.Path]::GetTempPath()) "stash-fiyat-$PID"
$folder = Join-Path $room 'StashFiyat'
New-Item -ItemType Directory $folder | Out-Null
try {
    # Yalnızca bu dosyalar girer: ayarların ve önbelleğin asla. / Never your settings or cache.
    Copy-Item (Join-Path $target 'release/stash-fiyat.exe'), 'paket/BENI-OKU.txt', 'paket/READ-ME.txt', 'paket/LISANSLAR.txt' $folder
    Compress-Archive $folder 'StashFiyat.zip' -Force
} finally {
    Remove-Item $room -Recurse
}
$sum = (Get-FileHash 'StashFiyat.zip' -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$PSScriptRoot/StashFiyat.zip.sha256", "$sum  StashFiyat.zip`n")
"StashFiyat.zip  $sum"
