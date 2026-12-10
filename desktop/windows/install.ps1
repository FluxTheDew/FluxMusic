# Flux Music'i bu klasörden kullanıcıya kurar: %LOCALAPPDATA%\Programs\FluxMusic
# Başlat menüsüne ve masaüstüne kısayol ekler. Kaldırmak için: install.cmd -Remove
# (Kitaplığın %APPDATA%\fluxtube-music içinde durur; kaldırınca silinmez.)
param([switch]$Remove, [string]$Dest = (Join-Path $env:LOCALAPPDATA 'Programs\FluxMusic'))
$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot
# Kaynak klasöründen (desktop\windows) çalıştırıldıysa derlenmiş paketi kullan; yoksa söyle.
if (-not (Test-Path (Join-Path $src 'FluxMusic.exe'))) {
    $built = Join-Path $src '..\build\windows\FluxMusic'
    if (Test-Path (Join-Path $built 'FluxMusic.exe')) { $src = (Resolve-Path $built).Path }
    elseif (-not $Remove) {
        Write-Host 'Bu klasörde FluxMusic.exe yok: burası kaynak klasörü, paket değil.' -ForegroundColor Red
        Write-Host 'Önce paketi derle:  powershell -ExecutionPolicy Bypass -File desktop\windows\package.ps1 -Mpv'
        Write-Host 'ya da Releases sayfasından FluxTube-Music-windows.zip indir.'
        exit 1
    }
}
$links = @(
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Flux Music.lnk'),
    (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Flux Music.lnk')
)
Get-Process FluxMusic -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($Dest, 'OrdinalIgnoreCase') } | ForEach-Object {
    $_.CloseMainWindow() | Out-Null
    if (-not $_.WaitForExit(8000)) { $_.Kill() }
}
if ($Remove) {
    $links | Where-Object { Test-Path $_ } | Remove-Item -Force
    if (Test-Path $Dest) { Remove-Item -Recurse -Force $Dest }
    'kaldırıldı (kitaplığın %APPDATA%\fluxtube-music içinde duruyor)'
    return
}
if ($src.TrimEnd('\') -ne $Dest.TrimEnd('\')) {
    if (Test-Path $Dest) { Remove-Item -Recurse -Force $Dest }
    New-Item -ItemType Directory -Force $Dest | Out-Null
    Copy-Item -Recurse -Force (Join-Path $src '*') $Dest
}
$exe = Join-Path $Dest 'FluxMusic.exe'
if (-not (Test-Path $exe)) { Write-Host "Kurulum başarısız: $exe oluşmadı." -ForegroundColor Red; exit 1 }
$shell = New-Object -ComObject WScript.Shell
foreach ($l in $links) {
    $s = $shell.CreateShortcut($l)
    $s.TargetPath = $exe; $s.WorkingDirectory = $Dest; $s.IconLocation = "$exe,0"
    $s.Description = 'YouTube Music ve SoundCloud çalar'
    $s.Save()
}
# Paket kendi Java'sı ve mpv'siyle gelir; gelmediyse (elle derlenmiş paket) winget ile kur.
function Need($what, $test, $id) {
    if (& $test) { return }
    if (Get-Command winget -ErrorAction SilentlyContinue) {
        "$what kuruluyor (winget)…"
        winget install --id $id -e --accept-source-agreements --accept-package-agreements
    } else { "UYARI: $what bulunamadı; kurman gerekiyor (winget install $id)" }
}
Need 'Java' { (Test-Path (Join-Path $Dest 'runtime\bin\java.exe')) -or (Get-Command java -ErrorAction SilentlyContinue) } 'EclipseAdoptium.Temurin.21.JRE'
Need 'mpv' { (Test-Path (Join-Path $Dest 'mpv\mpv.exe')) -or (Get-Command mpv -ErrorAction SilentlyContinue) } 'mpv-player.mpv-CI.MSVC'
"kuruldu: Başlat menüsünde 'Flux Music'"
