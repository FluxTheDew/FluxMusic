//! İşletim sistemine bağlı her şey burada: Linux ve Windows aynı adları sağlar, gerisi ortak koddur.

use std::path::PathBuf;

pub use sys::*;

/// Yerel saat.
pub struct Local {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
}

#[cfg(unix)]
mod sys {
    use super::*;
    use std::ffi::c_void;
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Command};
    use std::time::Duration;

    /// OpenGL sürücüsünü yükletmeyen ortam değişkeni; açılan programlara geçmemeli.
    const NO_GL: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";

    /// main'in ilk işi: bellek ayarları.
    pub fn init() {
        // glibc her iş parçacığına ayrı havuz açıp çözülen kapakların yerini geri vermiyor.
        unsafe { libc::mallopt(libc::M_ARENA_MAX, 2) };
        unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, 128 << 10) };
        // Çizim Vulkan'la yapılır; yedekteki OpenGL sürücüsü boşuna ~50 MB tutmasın. Vulkan olmazsa ui GL'yi açıp yeniden başlatır.
        if std::env::var_os("FLUX_GL").is_none() {
            unsafe { std::env::set_var(NO_GL, "/dev/null") };
        }
    }

    /// Yardımcı program.
    pub fn command(name: &str) -> Command {
        let mut c = Command::new(name);
        c.env_remove(NO_GL);
        c
    }

    /// Uygulama ölünce ölen süreç.
    pub fn spawn_tied(cmd: &mut Command) -> io::Result<Child> {
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        cmd.spawn()
    }

    /// Uygulama kapansa da süren süreç.
    pub fn spawn_free(cmd: &mut Command) -> io::Result<Child> {
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        cmd.spawn()
    }

    /// Ağda görünecek ad.
    pub fn computer() -> String {
        std::fs::read_to_string("/proc/sys/kernel/hostname").map(|s| s.trim().to_owned()).unwrap_or_default()
    }

    /// Eşitleme süreci oturumla birlikte başlasın / başlamasın.
    pub fn autostart(exe: &Path, on: bool) -> io::Result<()> {
        const UNIT: &str = "flux-music-sync.service";
        let cfg = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| std::env::home_dir().unwrap_or_default().join(".config"), PathBuf::from);
        let file = cfg.join("systemd/user").join(UNIT);
        let text = format!(
            "[Unit]\nDescription=Flux Music: istatistikleri diğer cihazlarla eşitler\n\n[Service]\nExecStart=\"{}\" --sync\nEnvironment=FLUX_UNIT=1\nRestart=always\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n",
            exe.display()
        );
        let run = |args: &[&str]| command("systemctl").arg("--user").args(args).output().map(drop);
        if on && std::fs::read_to_string(&file).is_ok_and(|t| t == text) || !on && !file.exists() {
            return Ok(());
        }
        if on {
            std::fs::create_dir_all(cfg.join("systemd/user"))?;
            std::fs::write(&file, text)?;
            run(&["daemon-reload"])?;
            return run(&["enable", UNIT]);
        }
        run(&["disable", UNIT])?;
        std::fs::remove_file(&file)?;
        run(&["daemon-reload"])
    }

    pub type Pipe = std::os::unix::net::UnixStream;

    pub fn connect(path: &Path, timeout: Option<Duration>) -> io::Result<Pipe> {
        let c = Pipe::connect(path)?;
        c.set_read_timeout(timeout)?;
        c.set_write_timeout(timeout)?;
        Ok(c)
    }

    pub fn mpv_pipe() -> PathBuf {
        let run = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
        run.join(format!("flux-music-mpv-{}.sock", std::process::id()))
    }

    pub fn discord_pipes() -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR"].iter().filter_map(std::env::var_os).map(Into::into).collect();
        dirs.push("/tmp".into());
        dirs.dedup();
        let subs = [
            "",
            "app/com.discordapp.Discord",
            "app/com.discordapp.DiscordCanary",
            "snap.discord",
            ".flatpak/dev.vencord.Vesktop/xdg-run",
            "app/dev.vencord.Vesktop",
        ];
        let all = dirs.iter().flat_map(|d| subs.iter().flat_map(move |s| (0..10).map(move |i| d.join(s).join(format!("discord-ipc-{i}")))));
        all.filter(|p| p.exists()).collect()
    }

    /// Chromium'u DevTools borusuyla (fd 3/4) aç: (süreç, bizim yazdığımız, bizim okuduğumuz).
    pub fn spawn_devtools(cmd: &mut Command) -> io::Result<(Child, File, File)> {
        let pipe = || -> io::Result<(OwnedFd, OwnedFd)> {
            let mut f = [0; 2];
            if unsafe { libc::pipe2(f.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(unsafe { (OwnedFd::from_raw_fd(f[0]), OwnedFd::from_raw_fd(f[1])) })
        };
        let ((their_in, our_out), (our_in, their_out)) = (pipe()?, pipe()?);
        let (i, o) = (their_in.as_raw_fd(), their_out.as_raw_fd());
        unsafe {
            cmd.pre_exec(move || {
                // Önce yükseğe kopyala: 3 ya da 4 zaten bizim borulardan biri olabilir.
                let (a, b) = (libc::fcntl(i, libc::F_DUPFD, 10), libc::fcntl(o, libc::F_DUPFD, 10));
                if a < 0 || b < 0 || libc::dup2(a, 3) < 0 || libc::dup2(b, 4) < 0 {
                    return Err(io::Error::last_os_error());
                }
                libc::close(a);
                libc::close(b);
                Ok(())
            });
        }
        let child = cmd.arg("--remote-debugging-pipe").spawn()?;
        Ok((child, File::from(our_out), File::from(our_in)))
    }

    pub fn open_url(url: &str) -> io::Result<()> {
        command("xdg-open").arg(url).spawn().map(drop)
    }

    /// Varsayılan tarayıcının adı, ör. "zen".
    pub fn default_browser() -> String {
        let out = Command::new("xdg-settings").args(["get", "default-web-browser"]).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_end_matches(".desktop").to_owned()).unwrap_or_default()
    }

    pub fn chromium() -> Option<PathBuf> {
        let names = [
            "chromium", "chromium-browser", "google-chrome-stable", "google-chrome", "brave", "brave-browser", "microsoft-edge-stable",
            "vivaldi-stable", "thorium-browser",
        ];
        let path = std::env::var_os("PATH").unwrap_or_default();
        names.iter().flat_map(|c| std::env::split_paths(&path).map(move |d| d.join(c))).find(|p| p.is_file())
    }

    /// Firefox ailesinin profil klasörlerini tutan klasörler.
    pub fn firefox_roots() -> Vec<PathBuf> {
        let home = std::env::home_dir().unwrap_or_default();
        let cfg = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
        let mut roots: Vec<PathBuf> = ["zen", "mozilla/firefox", "librewolf", "floorp"].iter().map(|r| cfg.join(r)).collect();
        let old = [".zen", ".mozilla/firefox", ".librewolf", ".floorp", ".waterfox", "snap/firefox/common/.mozilla/firefox"];
        roots.extend(old.iter().map(|r| home.join(r)));
        for app in std::fs::read_dir(home.join(".var/app")).into_iter().flatten().flatten() {
            roots.extend([".mozilla/firefox", ".zen", "config/zen", ".librewolf"].iter().map(|r| app.path().join(r)));
        }
        roots
    }

    pub fn data_home() -> PathBuf {
        std::env::var_os("XDG_DATA_HOME").map_or_else(|| std::env::home_dir().unwrap_or_default().join(".local/share"), PathBuf::from)
    }

    /// Dosyayı yalnız sahibi okusun.
    pub fn private(o: &mut std::fs::OpenOptions) -> &mut std::fs::OpenOptions {
        o.mode(0o600)
    }

    pub fn private_dir(d: &Path) {
        let _ = std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    }

    pub fn local_time(ms: i64) -> Local {
        let t = (ms / 1000) as libc::time_t;
        let mut tm = unsafe { std::mem::zeroed::<libc::tm>() };
        unsafe { libc::localtime_r(&t, &mut tm) };
        Local { year: tm.tm_year + 1900, month: tm.tm_mon as u32 + 1, day: tm.tm_mday as u32, hour: tm.tm_hour as u32, min: tm.tm_min as u32, sec: tm.tm_sec as u32 }
    }

    /// Ağ kartlarından biri açık mı?
    pub fn online() -> bool {
        let up = |e: std::fs::DirEntry| e.file_name() != "lo" && std::fs::read_to_string(e.path().join("operstate")).is_ok_and(|s| s.trim() == "up");
        std::fs::read_dir("/sys/class/net").map_or(true, |d| d.flatten().any(up))
    }

    /// Pencere açılamadığında kullanıcıya haber ver.
    pub fn alert(text: &str) {
        let _ = Command::new("notify-send").args(["Flux Music açılamadı", text]).status();
    }

    /// Açık olan kopyanın penceresini öne getir; başarıldıysa true.
    pub fn show_running() -> bool {
        false
    }

    pub fn set_window(_: &gpui::Window) {}

    /// Medya tuşlarının bağlanacağı pencere; henüz yoksa None.
    pub fn window() -> Option<*mut c_void> {
        Some(std::ptr::null_mut())
    }
}

#[cfg(windows)]
mod sys {
    use super::*;
    use std::ffi::c_void;
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Command};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Networking::WinInet::InternetGetConnectedState;
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Pipes::CreatePipe;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
    use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CreateEventW, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, MB_ICONERROR, MessageBoxW, SW_RESTORE, SetForegroundWindow, ShowWindow};

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
    }

    pub fn init() {
        // Güncellemeden kalan eski dosya; o sırada çalıştığı için silinememişti.
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::remove_file(exe.with_extension("old"));
        }
    }

    /// Yardımcı program: paketle gelen, winget/scoop ile kurulan ya da PATH'teki. Konsol penceresi açılmaz.
    pub fn command(name: &str) -> Command {
        if Path::new(name).is_absolute() {
            let mut c = Command::new(name);
            c.creation_flags(CREATE_NO_WINDOW);
            return c;
        }
        let file = format!("{name}.exe");
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let here = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(name).join(&file)));
        let spots = [
            here,
            var("LOCALAPPDATA").map(|d| d.join("Microsoft/WinGet/Links").join(&file)),
            var("USERPROFILE").map(|d| d.join("scoop/shims").join(&file)),
            var("ProgramFiles").map(|d| d.join(name).join(&file)),
        ];
        let found = spots.into_iter().flatten().find(|p| p.is_file());
        let mut c = Command::new(found.unwrap_or_else(|| file.into()));
        c.creation_flags(CREATE_NO_WINDOW);
        c
    }

    /// Uygulama ölünce ölen süreç: iş nesnesinin tek tutamacı bizde, kapanınca içindekiler de kapanır.
    pub fn spawn_tied(cmd: &mut Command) -> io::Result<Child> {
        static JOB: OnceLock<usize> = OnceLock::new();
        let child = cmd.spawn()?;
        let job = *JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(null(), null());
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32);
            job as usize
        });
        unsafe { AssignProcessToJobObject(job as HANDLE, child.as_raw_handle()) };
        Ok(child)
    }

    /// Uygulama kapansa da süren süreç.
    pub fn spawn_free(cmd: &mut Command) -> io::Result<Child> {
        cmd.spawn()
    }

    /// Ağda görünecek ad.
    pub fn computer() -> String {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }

    /// Eşitleme süreci oturumla birlikte başlasın / başlamasın.
    pub fn autostart(exe: &Path, on: bool) -> io::Result<()> {
        let (key, name) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Run"), wide("FluxMusicSync"));
        let r = unsafe {
            if on {
                let v = wide(&format!("\"{}\" --sync", exe.display()));
                RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, v.as_ptr().cast(), size_of_val(&v[..]) as u32)
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
            }
        };
        if r == ERROR_SUCCESS || !on && r == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(io::Error::from_raw_os_error(r as i32)) }
    }

    /// Adlandırılmış boru. Örtüşen (overlapped) G/Ç: bir iş parçacığı okurken diğeri yazabilsin.
    #[derive(Clone)]
    pub struct Pipe {
        file: Arc<File>,
        timeout: u32,
    }

    pub fn connect(path: &Path, timeout: Option<Duration>) -> io::Result<Pipe> {
        let file = std::fs::OpenOptions::new().read(true).write(true).custom_flags(FILE_FLAG_OVERLAPPED).open(path)?;
        Ok(Pipe { file: Arc::new(file), timeout: timeout.map_or(INFINITE, |t| t.as_millis() as u32) })
    }

    impl Pipe {
        pub fn try_clone(&self) -> io::Result<Pipe> {
            Ok(self.clone())
        }

        fn wait(&self, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> io::Result<usize> {
            let h = self.file.as_raw_handle();
            unsafe {
                let event = CreateEventW(null(), 1, 0, null());
                if event.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let event = OwnedHandle::from_raw_handle(event);
                let mut o: OVERLAPPED = std::mem::zeroed();
                o.hEvent = event.as_raw_handle();
                if start(h, &mut o) == 0 && GetLastError() != ERROR_IO_PENDING {
                    return Err(io::Error::last_os_error());
                }
                if WaitForSingleObject(o.hEvent, self.timeout) != WAIT_OBJECT_0 {
                    CancelIoEx(h, &o);
                }
                // Sistem tampona yazmayı bitirene kadar dönme.
                let mut n = 0;
                if GetOverlappedResult(h, &o, &mut n, 1) == 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
            }
        }
    }

    impl Read for Pipe {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let r = self.wait(|h, o| unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, null_mut(), o) });
            // Karşı taraf kapattı: dosya sonu.
            r.or_else(|e| if e.kind() == io::ErrorKind::BrokenPipe { Ok(0) } else { Err(e) })
        }
    }

    impl Write for Pipe {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.wait(|h, o| unsafe { WriteFile(h, buf.as_ptr(), buf.len() as u32, null_mut(), o) })
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    pub fn mpv_pipe() -> PathBuf {
        format!(r"\\.\pipe\flux-music-mpv-{}", std::process::id()).into()
    }

    pub fn discord_pipes() -> Vec<PathBuf> {
        (0..10).map(|i| format!(r"\\.\pipe\discord-ipc-{i}").into()).collect()
    }

    /// Chromium'u DevTools borusuyla aç: (süreç, bizim yazdığımız, bizim okuduğumuz).
    pub fn spawn_devtools(cmd: &mut Command) -> io::Result<(Child, File, File)> {
        let pipe = || -> io::Result<(OwnedHandle, OwnedHandle)> {
            let inherit = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
            let (mut r, mut w) = (null_mut(), null_mut());
            if unsafe { CreatePipe(&mut r, &mut w, &inherit, 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(unsafe { (OwnedHandle::from_raw_handle(r), OwnedHandle::from_raw_handle(w)) })
        };
        let ((their_in, our_out), (our_in, their_out)) = (pipe()?, pipe()?);
        for h in [&our_out, &our_in] {
            unsafe { SetHandleInformation(h.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) };
        }
        let ends = format!("--remote-debugging-io-pipes={},{}", their_in.as_raw_handle() as usize, their_out.as_raw_handle() as usize);
        let child = cmd.args(["--remote-debugging-pipe", &ends]).spawn()?;
        Ok((child, File::from(our_out), File::from(our_in)))
    }

    pub fn open_url(url: &str) -> io::Result<()> {
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn().map(drop)
    }

    /// Varsayılan tarayıcının kayıt adı, ör. "FirefoxURL-308046B0AF4A39CB".
    pub fn default_browser() -> String {
        let key = wide(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice");
        let mut buf = [0u16; 256];
        let mut len = size_of_val(&buf) as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide("ProgId").as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut len) };
        if r != ERROR_SUCCESS {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize / 2]).trim_end_matches('\0').into()
    }

    pub fn chromium() -> Option<PathBuf> {
        let exes = [
            "Microsoft/Edge/Application/msedge.exe",
            "Google/Chrome/Application/chrome.exe",
            "BraveSoftware/Brave-Browser/Application/brave.exe",
            "Vivaldi/Application/vivaldi.exe",
            "Chromium/Application/chrome.exe",
            "Thorium/Application/thorium.exe",
        ];
        let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(Into::into).collect();
        exes.iter().flat_map(|e| roots.iter().map(move |r| r.join(e))).find(|p| p.is_file())
    }

    pub fn firefox_roots() -> Vec<PathBuf> {
        let names = ["zen", "Mozilla/Firefox", "librewolf", "Floorp", "Waterfox", "Mullvad/MullvadBrowser"];
        names.iter().map(|n| data_home().join(n).join("Profiles")).collect()
    }

    pub fn data_home() -> PathBuf {
        std::env::var_os("APPDATA").map_or_else(|| std::env::home_dir().unwrap_or_default().join("AppData/Roaming"), PathBuf::from)
    }

    /// %APPDATA% zaten yalnız sahibine açık.
    pub fn private(o: &mut std::fs::OpenOptions) -> &mut std::fs::OpenOptions {
        o
    }

    pub fn private_dir(_: &Path) {}

    pub fn local_time(ms: i64) -> Local {
        // FILETIME: 1601'den beri 100 ns'lik adımlar.
        let t = (ms + 11_644_473_600_000).max(0) as u64 * 10_000;
        let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut utc, mut l) = unsafe { (std::mem::zeroed(), std::mem::zeroed::<SYSTEMTIME>()) };
        unsafe {
            FileTimeToSystemTime(&ft, &mut utc);
            SystemTimeToTzSpecificLocalTime(null(), &utc, &mut l);
        }
        Local { year: l.wYear.into(), month: l.wMonth.into(), day: l.wDay.into(), hour: l.wHour.into(), min: l.wMinute.into(), sec: l.wSecond.into() }
    }

    pub fn online() -> bool {
        unsafe { InternetGetConnectedState(&mut 0, 0) != 0 }
    }

    pub fn alert(text: &str) {
        unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("Flux Music açılamadı").as_ptr(), MB_ICONERROR) };
    }

    /// Açık olan kopyanın penceresini öne getir; başarıldıysa true.
    pub fn show_running() -> bool {
        // Sınıf adı GPUI'nin.
        let h = unsafe { FindWindowW(wide("Zed::Window").as_ptr(), wide("Flux Music").as_ptr()) };
        if h.is_null() {
            return false;
        }
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        }
        true
    }

    static WINDOW: AtomicIsize = AtomicIsize::new(0);

    pub fn set_window(w: &gpui::Window) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(h)) = HasWindowHandle::window_handle(w).map(|h| h.as_raw()) {
            WINDOW.store(h.hwnd.get(), Relaxed);
        }
    }

    pub fn window() -> Option<*mut c_void> {
        Some(WINDOW.load(Relaxed)).filter(|h| *h != 0).map(|h| h as *mut c_void)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    #[test]
    fn local_time_is_a_real_date() {
        let t = local_time(1_700_000_000_000); // 14 Kasım 2023 22:13:20 UTC
        assert_eq!((t.year, t.month), (2023, 11));
        assert!((14..=15).contains(&t.day) && t.hour < 24 && t.sec == 20);
    }

    /// Chromium kurulu makinede (CI) DevTools borusu gerçekten konuşuyor mu.
    #[test]
    fn devtools_pipe_answers() {
        let Some(exe) = chromium() else { return };
        let profile = crate::store::dir().join("devtools");
        let mut cmd = std::process::Command::new(exe);
        cmd.arg(format!("--user-data-dir={}", profile.display())).args(["--headless=new", "--no-first-run", "--no-sandbox", "about:blank"]);
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let (mut child, mut tx, rx) = spawn_devtools(&mut cmd).unwrap();
        tx.write_all(b"{\"id\":1,\"method\":\"Browser.getVersion\"}\0").unwrap();
        let mut b = vec![];
        BufReader::new(rx).read_until(0, &mut b).unwrap();
        let _ = tx.write_all(b"{\"id\":2,\"method\":\"Browser.close\"}\0");
        let _ = child.wait();
        assert!(String::from_utf8_lossy(&b).contains("\"id\":1"), "yanıt: {}", String::from_utf8_lossy(&b));
    }
}
