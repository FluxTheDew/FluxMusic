# Windows paketini hazırlar: desktop\build\distributions\FluxTube-Music-windows.zip
# İçinde: FluxMusic.exe (pencere), lib\ (çekirdek), web\ (arayüz), runtime\ (küçültülmüş Java),
# mpv\ (-Mpv verilirse). Paket kendi kendine yeter: Java ya da mpv kurmak gerekmez.
# Gerekenler: JDK 21+ (JAVA_HOME ya da PATH). Kullanım:
#   powershell -ExecutionPolicy Bypass -File desktop\windows\package.ps1 [-Mpv] [-SkipGradle]
param([switch]$Mpv, [switch]$SkipGradle, [string]$MpvVersion = '0.42.0')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$build = Join-Path $root 'desktop\build'
$stage = Join-Path $build 'windows\FluxMusic'

$javaHome = $env:JAVA_HOME
if (-not $javaHome -or -not (Test-Path "$javaHome\bin\jlink.exe")) {
    $j = Get-Command jlink.exe -ErrorAction SilentlyContinue
    if (-not $j) { throw 'JDK bulunamadı: JAVA_HOME ayarla (JDK 21+)' }
    $javaHome = Split-Path (Split-Path $j.Source)
}

if (-not $SkipGradle) {
    & (Join-Path $root 'gradlew.bat') --no-daemon -q -p (Join-Path $root 'desktop') installDist
    if ($LASTEXITCODE -ne 0) { throw 'gradle başarısız' }
}

if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
& (Join-Path $PSScriptRoot 'build.ps1') -Out $stage
Copy-Item -Recurse (Join-Path $build 'install\fluxtube-desktop\lib') (Join-Path $stage 'lib')
Copy-Item -Recurse (Join-Path $root 'app\src\main\assets\web') (Join-Path $stage 'web')
Copy-Item (Join-Path $PSScriptRoot 'install.ps1'), (Join-Path $PSScriptRoot 'install.cmd') $stage

# Küçültülmüş Java: sadece çekirdeğin kullandığı modüller (~45 MB).
& "$javaHome\bin\jlink.exe" --add-modules 'java.base,java.sql,java.xml,java.logging,java.naming,java.desktop,java.management,jdk.httpserver,jdk.crypto.ec,jdk.unsupported' `
    --strip-debug --no-header-files --no-man-pages --compress zip-6 --output (Join-Path $stage 'runtime')
if ($LASTEXITCODE -ne 0) { throw 'jlink başarısız' }

if ($Mpv) {
    $cache = Join-Path $build "windows\mpv-$MpvVersion"
    if (-not (Test-Path "$cache\mpv.exe")) {
        New-Item -ItemType Directory -Force $cache | Out-Null
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $zip = Join-Path $cache 'mpv.zip'
        Invoke-WebRequest -UseBasicParsing "https://github.com/mpv-player/mpv/releases/download/v$MpvVersion/mpv-v$MpvVersion-x86_64-pc-windows-msvc.zip" -OutFile $zip
        Expand-Archive -Force $zip $cache
        Remove-Item $zip
    }
    New-Item -ItemType Directory -Force (Join-Path $stage 'mpv') | Out-Null
    Get-ChildItem $cache -File | Where-Object { $_.Extension -in '.exe', '.dll' } | Copy-Item -Destination (Join-Path $stage 'mpv')
}

$dist = Join-Path $build 'distributions'
New-Item -ItemType Directory -Force $dist | Out-Null
$zipOut = Join-Path $dist 'FluxTube-Music-windows.zip'
if (Test-Path $zipOut) { Remove-Item $zipOut }
# Windows'un tar'ı (bsdtar) zip de yazar; Compress-Archive ters bölülü yollar üretiyor.
& "$env:WINDIR\System32\tar.exe" -a -c -f $zipOut -C (Split-Path $stage) 'FluxMusic'
if ($LASTEXITCODE -ne 0) { throw 'zip başarısız' }
"{0} ({1:N1} MB)" -f $zipOut, ((Get-Item $zipOut).Length / 1MB)
