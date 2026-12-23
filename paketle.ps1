# Programı derler ve dağıtılacak zip'i yapar. / Builds the program and the zip to hand out.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw 'Derlenemedi / Build failed' }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$room = Join-Path ([IO.Path]::GetTempPath()) "poe2-hermes-$PID"
$folder = Join-Path $room 'Poe2Hermes'
New-Item -ItemType Directory $folder | Out-Null
try {
    # Yalnızca bu dosyalar girer: ayarların ve önbelleğin asla. / Never your settings or cache.
    Copy-Item (Join-Path $target 'release/poe2-hermes.exe'), 'paket/BENI-OKU.txt', 'paket/READ-ME.txt', 'paket/LISANSLAR.txt' $folder
    # Windows'un kendi tar'ı: eski PowerShell'in zip'inde klasör ayracı yanlış. / Old PowerShell writes wrong separators.
    if (Test-Path 'Poe2Hermes.zip') { Remove-Item 'Poe2Hermes.zip' }
    & "$env:SystemRoot\System32\tar.exe" -a -cf 'Poe2Hermes.zip' -C $room 'Poe2Hermes'
    if ($LASTEXITCODE -ne 0) { throw 'Zip yapılamadı / Zip failed' }
} finally {
    Remove-Item $room -Recurse
}
$sum = (Get-FileHash 'Poe2Hermes.zip' -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$PSScriptRoot/Poe2Hermes.zip.sha256", "$sum  Poe2Hermes.zip`n")
"Poe2Hermes.zip  $sum"
