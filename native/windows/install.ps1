# Flux Music'i bu paketten kullanıcıya kurar: %LOCALAPPDATA%\Programs\FluxMusic
# Başlat menüsüne ve masaüstüne kısayol ekler. Kaldırmak için: install.cmd -Remove
# (Kitaplığın %APPDATA%\flux-music içinde durur; kaldırınca silinmez.)
param([switch]$Remove)
$ErrorActionPreference = 'Stop'
$src = $PSScriptRoot
$dest = Join-Path $env:LOCALAPPDATA 'Programs\FluxMusic'
$exe = Join-Path $dest 'flux-music.exe'
if (-not $Remove -and -not (Test-Path (Join-Path $src 'flux-music.exe'))) {
    Write-Host 'Burada flux-music.exe yok: önce Releases sayfasındaki zip dosyasını aç.' -ForegroundColor Red
    exit 1
}
$links = 'Programs', 'DesktopDirectory' | ForEach-Object { Join-Path ([Environment]::GetFolderPath($_)) 'Flux Music.lnk' }
# Açıksa kapat (eski sürümün adı FluxMusic'ti).
Get-Process flux-music, FluxMusic -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($dest, 'OrdinalIgnoreCase') } | ForEach-Object {
    # Penceresiz olan eşitleme süreci; kapatılmayı beklemez.
    if (-not $_.CloseMainWindow()) { $_.Kill(); $_.WaitForExit(); return }
    if (-not $_.WaitForExit(8000)) { $_.Kill(); $_.WaitForExit() }
}
$fresh = $src.TrimEnd('\') -ne $dest # kurulu klasörün içinden çalıştırıldıysa kendini silmesin
if (($Remove -or $fresh) -and (Test-Path $dest)) { Remove-Item -Recurse -Force $dest }
if ($Remove) {
    Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' FluxMusicSync -ErrorAction SilentlyContinue
    $links | Where-Object { Test-Path $_ } | Remove-Item -Force
    'kaldırıldı (kitaplığın %APPDATA%\flux-music içinde duruyor)'
    return
}
if ($fresh) {
    New-Item -ItemType Directory -Force $dest | Out-Null
    Copy-Item -Recurse -Force (Join-Path $src '*') $dest
    # Zip internetten indi diye işaretli kalırsa Windows her açılışta uyarı gösterir; kurmayı kullanıcı seçti.
    Get-ChildItem -Recurse -File $dest | Unblock-File
}
$shell = New-Object -ComObject WScript.Shell
foreach ($l in $links) {
    $s = $shell.CreateShortcut($l)
    $s.TargetPath = $exe; $s.WorkingDirectory = $dest; $s.IconLocation = "$exe,0"
    $s.Description = 'YouTube Music ve SoundCloud çalar'
    $s.Save()
}
# Masaüstü eski simgeyi önbellekten göstermesin.
& "$env:WINDIR\System32\ie4uinit.exe" -show
if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
    'Not: SoundCloud indirmeleri için ffmpeg gerekir:  winget install Gyan.FFmpeg'
}
"kuruldu: Başlat menüsünde 'Flux Music'"
