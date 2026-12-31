. "$PSScriptRoot\lib.ps1"
$zip = "$PSScriptRoot\..\native\target\dist\Flux-Music-windows-x86_64.zip"
$tmp="$env:RUNNER_TEMP\n"; New-Item -ItemType Directory -Force $tmp | Out-Null
& "$env:WINDIR\System32\tar.exe" -xf $zip -C $tmp
# Gezgin'in yaptigi gibi: internetten indi isareti
Get-ChildItem -Recurse -File $tmp | % { Set-Content -Path $_.FullName -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3" }
cmd /c "$tmp\flux-music\install.cmd"
$exe="$env:LOCALAPPDATA\Programs\FluxMusic\flux-music.exe"
"MOTW kaldi mi: $(@(Get-ChildItem -Recurse -File (Split-Path $exe) | ? { Get-Item $_.FullName -Stream Zone.Identifier -EA 0 }).Count)"
$desk=[Environment]::GetFolderPath('DesktopDirectory')
foreach($s in 48,256){ "exe $s : $([W]::Extract($exe,$s,"$shots\exe-$s.png")) lnk: $([W]::Shell("$desk\Flux Music.lnk",$s,"$shots\lnk-$s.png"))" }
$env:FLUX_MPV_ARGS='--ao=null'
# 4 dakikalik ses dosyasi: YouTube bu makinelere akis vermiyor
$wav="$env:RUNNER_TEMP\ses.wav"; $n=8000*240; $w=New-Object IO.BinaryWriter([IO.File]::Create($wav))
$w.Write([Text.Encoding]::ASCII.GetBytes('RIFF'));$w.Write([int](36+$n));$w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '));$w.Write([int]16);$w.Write([int16]1);$w.Write([int16]1);$w.Write([int]8000);$w.Write([int]8000);$w.Write([int16]1);$w.Write([int16]8);$w.Write([Text.Encoding]::ASCII.GetBytes('data'));$w.Write([int]$n);$w.Write((New-Object byte[] $n));$w.Close()
$env:FLUX_TEST_STREAM=$wav
Start-Process "$desk\Flux Music.lnk"; Start-Sleep 14
$p=Get-Process flux-music -EA 0; $h=$p.MainWindowHandle; "PROC $($p.Id) HWND $h mpv $((Get-Process mpv -EA 0).Id)"
$r=New-Object W+R; [W]::GetWindowRect($h,[ref]$r)|Out-Null; "RECT $($r.L) $($r.T) $($r.Rt) $($r.B)"
function Click($x,$y,$n=1){ [W]::SetCursorPos($r.L+$x,$r.T+$y)|Out-Null; Start-Sleep -m 200; 1..$n|%{[W]::mouse_event(2,0,0,0,0);[W]::mouse_event(4,0,0,0,0);Start-Sleep -m 60} }
Shot 'app1'
[W]::SetForegroundWindow($h)|Out-Null
Click 458 299 2; Start-Sleep 45; Shot 'app2'
Click 80 236; Start-Sleep 3; Shot 'app3'
[W]::SetCursorPos($r.L+460,$r.T+450)|Out-Null; 1..12|%{[W]::Wheel(-480);Start-Sleep -m 80}; Start-Sleep 1; Shot 'app3b'
[Windows.Forms.SendKeys]::SendWait('^f'); Start-Sleep 1; [Windows.Forms.SendKeys]::SendWait('daft punk{ENTER}'); Start-Sleep 8; Shot 'app4'
"ALIVE $(-not (Get-Process -Id $p.Id -EA 0).HasExited)"
[W]::ShowWindow($h,6)|Out-Null; Start-Sleep 2
$q=Start-Process $exe -PassThru; Start-Sleep 4; "IKINCI kapandi=$($q.HasExited) kod=$($q.ExitCode) onde=$([W]::GetForegroundWindow() -eq $h) kucuk=$([W]::IsIconic($h))"; Shot 'second'
$p.CloseMainWindow()|Out-Null; "KAPANDI $($p.WaitForExit(8000)) mpv kaldi: $(@(Get-Process mpv -EA 0).Count)"
Get-ChildItem "$env:APPDATA\flux-music" | % { "$($_.Name) $($_.Length)" }
if(Test-Path "$env:APPDATA\flux-music\hata.txt"){ Get-Content -Encoding UTF8 "$env:APPDATA\flux-music\hata.txt" }
Dump
