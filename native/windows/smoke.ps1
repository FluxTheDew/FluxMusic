# CI denemesi: paketi kur, uygulamayı aç, pencere ve mpv ayakta mı bak, kaldır.
# Kendi bilgisayarında çalıştırma: kurulu Flux Music'in üstüne kurar, sonra kaldırır.
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'HATA: yalnız CI içindir' }
$tmp = Join-Path $env:RUNNER_TEMP 'flux'
New-Item -ItemType Directory -Force $tmp | Out-Null
& "$env:WINDIR\System32\tar.exe" -xf (Join-Path $PSScriptRoot '..\target\dist\Flux-Music-windows-x86_64.zip') -C $tmp
& "$tmp\flux-music\install.ps1"
$env:FLUX_MPV_ARGS = '--ao=null'
$exe = Join-Path $env:LOCALAPPDATA 'Programs\FluxMusic\flux-music.exe'
$app = Start-Process $exe -ArgumentList '--data', "$tmp\data" -RedirectStandardError "$tmp\log.txt" -PassThru
Start-Sleep 20
$app.Refresh()
$log = Get-Content -Encoding UTF8 "$tmp\log.txt"
$log
if ($app.HasExited) { throw "HATA: uygulama kapandı ($($app.ExitCode)) $log" }
if (-not $app.MainWindowHandle -or $app.MainWindowHandle -eq 0) { throw "HATA: pencere açılmadı $log" }
if (-not (Get-Process mpv -ErrorAction SilentlyContinue)) { throw "HATA: mpv çalışmıyor $log" }
if ($log -match 'medya tuşları') { throw "HATA: $log" }
# Uygulama zorla kapansa da mpv ardında kalmamalı.
$app.Kill(); $app.WaitForExit(); Start-Sleep 2
if (Get-Process mpv -ErrorAction SilentlyContinue) { throw 'HATA: mpv sahipsiz kaldı' }
& "$tmp\flux-music\install.ps1" -Remove
if (Test-Path $exe) { throw 'HATA: kaldırılmadı' }
'deneme tamam'
