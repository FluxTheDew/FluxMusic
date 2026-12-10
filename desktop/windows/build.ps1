# FluxMusic.exe'yi (Windows penceresi) derler. Windows'la gelen derleyiciyi (csc) kullanır;
# Visual Studio ya da .NET SDK gerekmez. WebView2 SDK'sı nuget.org'dan bir kez indirilir.
# Kullanım: powershell -ExecutionPolicy Bypass -File build.ps1 [-Out <klasör>]
param([string]$Out = (Join-Path $PSScriptRoot '..\build\windows\launcher'))
$ErrorActionPreference = 'Stop'
$ver = '1.0.4078.44'
$sdk = Join-Path $PSScriptRoot "..\build\windows\webview2-$ver"
if (-not (Test-Path (Join-Path $sdk 'lib\net462\Microsoft.Web.WebView2.Core.dll'))) {
    New-Item -ItemType Directory -Force $sdk | Out-Null
    $zip = Join-Path $sdk 'sdk.zip'
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -UseBasicParsing "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$ver/microsoft.web.webview2.$ver.nupkg" -OutFile $zip
    Expand-Archive -Force $zip $sdk
    Remove-Item $zip
}
$lib = Join-Path $sdk 'lib\net462'
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path $csc)) { throw "csc bulunamadı: $csc" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
& $csc /nologo /target:winexe /platform:x64 /optimize+ /utf8output /codepage:65001 `
    "/out:$Out\FluxMusic.exe" "/win32icon:$PSScriptRoot\flux.ico" "/win32manifest:$PSScriptRoot\FluxMusic.manifest" `
    "/resource:$PSScriptRoot\flux.ico,flux.ico" `
    /r:System.dll /r:System.Core.dll /r:System.Drawing.dll /r:System.Windows.Forms.dll `
    "/r:$lib\Microsoft.Web.WebView2.Core.dll" "/r:$lib\Microsoft.Web.WebView2.WinForms.dll" `
    "$PSScriptRoot\FluxMusic.cs"
if ($LASTEXITCODE -ne 0) { throw "derleme başarısız ($LASTEXITCODE)" }
Copy-Item "$lib\Microsoft.Web.WebView2.Core.dll", "$lib\Microsoft.Web.WebView2.WinForms.dll" $Out
Copy-Item (Join-Path $sdk 'runtimes\win-x64\native\WebView2Loader.dll') $Out
"FluxMusic.exe -> $Out"
