. "$PSScriptRoot\lib.ps1"
"SCREEN $([Windows.Forms.Screen]::PrimaryScreen.Bounds)"; (Get-CimInstance Win32_VideoController).Name; (Get-CimInstance Win32_OperatingSystem).Caption
$zip = "$PSScriptRoot\..\native\target\dist\Flux-Music-windows-x86_64.zip"
$tmp="$env:RUNNER_TEMP\n"; New-Item -ItemType Directory -Force $tmp | Out-Null
& "$env:WINDIR\System32\tar.exe" -xf $zip -C $tmp
Get-ChildItem -Recurse $tmp | % { "$($_.FullName) $($_.Length)" }
cmd /c "$tmp\flux-music\install.cmd"
$exe="$env:LOCALAPPDATA\Programs\FluxMusic\flux-music.exe"
$desk=[Environment]::GetFolderPath('DesktopDirectory')
foreach($s in 16,32,48,64,96,128,256){ "exe $s : $([W]::Extract($exe,$s,"$shots\exe-$s.png")) lnk: $([W]::Shell("$desk\Flux Music.lnk",$s,"$shots\lnk-$s.png")) newico: $([W]::Extract("$PSScriptRoot\new.ico",$s,"$shots\newico-$s.png"))" }
Shot 'desk'
$env:FLUX_MPV_ARGS='--ao=null'
Start-Process "$desk\Flux Music.lnk"; Start-Sleep 15
$p=Get-Process flux-music -ErrorAction SilentlyContinue; "PROC $($p.Id) HWND $($p.MainWindowHandle) mpv $((Get-Process mpv -EA 0).Id)"
Shot 'app1'
$h=$p.MainWindowHandle; "class hIcon $([W]::GetClassLongPtr($h,-14)) small $([W]::GetClassLongPtr($h,-34)) WM_GETICON $([W]::SendMessage($h,0x7f,[IntPtr]1,[IntPtr]0))"
[W]::SetForegroundWindow($h)|Out-Null; [Windows.Forms.SendKeys]::SendWait('^f'); Start-Sleep 1; [Windows.Forms.SendKeys]::SendWait('daft punk{ENTER}'); Start-Sleep 12; Shot 'app2'
$r=New-Object W+R; [W]::GetWindowRect($h,[ref]$r)|Out-Null; "RECT $($r.L) $($r.T) $($r.Rt) $($r.B)"
$x=[int]($r.L+($r.Rt-$r.L)*0.5); $y=[int]($r.T+($r.B-$r.T)*0.45); [W]::SetCursorPos($x,$y)|Out-Null; 1..2|%{[W]::mouse_event(2,0,0,0,0);[W]::mouse_event(4,0,0,0,0);Start-Sleep -m 60}; Start-Sleep 15; Shot 'app3'
"ALIVE $(-not (Get-Process -Id $p.Id -EA 0).HasExited)"
Start-Process "$desk\Flux Music.lnk"; Start-Sleep 4; Shot 'second'
Get-WinEvent -FilterHashtable @{LogName='Application';Level=2} -MaxEvents 5 -EA 0 | % { $_.Message }
Get-Process flux-music -EA 0 | Stop-Process -Force
Dump
