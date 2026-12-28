# Dağıtım paketi: native\target\dist\Flux-Music-windows-x86_64.zip (uygulama, mpv ve kurulum betiği)
#   powershell -ExecutionPolicy Bypass -File native\windows\package.ps1
$ErrorActionPreference = 'Stop'
$mpv = '0.42.0'
Set-Location (Split-Path $PSScriptRoot)
cargo build --release --locked
if ($LASTEXITCODE) { throw 'derlenemedi' }
$out = 'target\dist'
$stage = "$out\flux-music"
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force "$stage\mpv", "$out\mpv" | Out-Null
Copy-Item 'target\release\flux-music.exe', 'windows\install.ps1', 'windows\install.cmd' $stage
Invoke-WebRequest -UseBasicParsing "https://github.com/mpv-player/mpv/releases/download/v$mpv/mpv-v$mpv-x86_64-pc-windows-msvc.zip" -OutFile "$out\mpv.zip"
Expand-Archive "$out\mpv.zip" "$out\mpv"
Get-ChildItem "$out\mpv" -File | Where-Object { $_.Extension -in '.exe', '.dll' } | Copy-Item -Destination "$stage\mpv"
if (-not (Test-Path "$stage\mpv\mpv.exe")) { throw 'pakette mpv.exe yok' }
# Windows'un kendi tar'ı zip de yazar; Compress-Archive ters bölülü yollar üretiyor.
& "$env:WINDIR\System32\tar.exe" -a -c -f "$out\Flux-Music-windows-x86_64.zip" -C $out flux-music
if ($LASTEXITCODE) { throw 'zip başarısız' }
