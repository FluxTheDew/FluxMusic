. "$PSScriptRoot\lib.ps1"
$tmp="$env:RUNNER_TEMP\o"; New-Item -ItemType Directory -Force $tmp | Out-Null
Invoke-WebRequest -UseBasicParsing 'https://github.com/FluxTheDew/FluxMusic/releases/download/v0.1.30/FluxTube-Music-windows.zip' -OutFile "$tmp\a.zip"
Expand-Archive "$tmp\a.zip" "$tmp\x"
if ($args[0] -eq 'motw') { Get-ChildItem -Recurse -File "$tmp\x" | % { Set-Content -Path $_.FullName -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3" } }
cmd /c "$tmp\x\FluxMusic\install.cmd"
$desk=[Environment]::GetFolderPath('DesktopDirectory'); $exe="$env:LOCALAPPDATA\Programs\FluxMusic\FluxMusic.exe"
foreach($s in 16,32,48,64,96,128,256){ "exe $s : $([W]::Extract($exe,$s,"$shots\oexe-$s.png")) lnk: $([W]::Shell("$desk\Flux Music.lnk",$s,"$shots\olnk-$s.png"))" }
$app = Start-Process $exe -PassThru; Start-Sleep 20; $app.Refresh(); "EXITED $($app.HasExited) $($app.ExitCode)"; Get-Process | ? { $_.Path -like '*FluxMusic*' } | % { "$($_.Name) $($_.MainWindowTitle)" }
Shot 'old'
Get-ChildItem "$env:APPDATA\fluxtube-music" -EA 0 | % Name
Get-WinEvent -FilterHashtable @{LogName='Application';Level=2} -MaxEvents 4 -EA 0 | % { $_.Message }
Dump
