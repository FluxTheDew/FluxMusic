// Flux Music'in Windows penceresi: çekirdeği (Java) başlatır, arayüzü WebView2 ile kendi
// penceresinde açar. Linux'taki dist/fluxtube-music betiğinin karşılığı.
//
// - Çekirdek 42 koduyla çıkarsa (güncelleme) update-new/ klasörünü yerine taşır, yeniden başlatır.
// - Kapanırken çekirdeğe "quit" der: sıra kaydedilir, mpv kapanır.
// - --pick-folder / --pick-image: çekirdeğin istediği seçme pencereleri (yolu stdout'a yazar).
//
// Windows'la gelen derleyiciyle (csc, C# 5) derlenir: build.ps1. Yeni dil özellikleri kullanma.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Net;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

static class Program
{
    public const string Title = "Flux Music";
    const int RESTART = 42;

    [DllImport("shell32.dll", SetLastError = true)]
    static extern int SetCurrentProcessExplicitAppUserModelID([MarshalAs(UnmanagedType.LPWStr)] string id);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern uint RegisterWindowMessage(string name);
    [DllImport("user32.dll")]
    static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

    // FLUX_INSTANCE: ikinci, bağımsız bir kopya (geliştirme / deneme). Kurulu uygulama açıkken
    // ayrı pencere, ayrı tarayıcı verisi; kitaplık için --data ile ayrı klasör ver.
    static readonly string Instance = Environment.GetEnvironmentVariable("FLUX_INSTANCE") ?? "";
    public static readonly uint ShowMsg = RegisterWindowMessage("FluxMusic.Show" + Instance);
    public static readonly string Home = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
    public static readonly string Local = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "FluxMusic" + Instance);

    [STAThread]
    static int Main(string[] args)
    {
        if (args.Length > 0 && args[0] == "--pick-folder") return Pickers.Folder(Arg(args, 1), Arg(args, 2));
        if (args.Length > 0 && args[0] == "--pick-image") return Pickers.Image(Arg(args, 1));
        // Bekleyen güncellemeyi (update-new\) pencere açmadan yerine koy.
        if (args.Length > 0 && args[0] == "--apply-update")
        {
            try { Updates.Apply(); return 0; }
            catch (Exception e) { Log("güncelleme uygulanamadı: " + e); return 1; }
        }

        bool first;
        using (var one = new Mutex(true, "FluxMusic.Window" + Instance, out first))
        {
            if (!first)
            {
                // Zaten açık: o pencereyi öne getir.
                PostMessage((IntPtr)0xffff, ShowMsg, IntPtr.Zero, IntPtr.Zero);
                return 0;
            }
            SetCurrentProcessExplicitAppUserModelID("FluxTheDew.FluxMusic");
            Directory.CreateDirectory(Local);
            Updates.Cleanup();
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            var form = new MainForm(args);
            Application.Run(form);
            if (form.Relaunch)
            {
                one.ReleaseMutex();
                Process.Start(new ProcessStartInfo(Path.Combine(Home, "FluxMusic.exe"), Quote(args)) { UseShellExecute = false });
            }
            return 0;
        }
    }

    static string Arg(string[] a, int i) { return i < a.Length ? a[i] : ""; }

    /// <summary>Windows komut satırı kurallarıyla tırnakla (sondaki ters bölüler ikilenir).</summary>
    public static string Quote(IEnumerable<string> args)
    {
        var sb = new StringBuilder();
        foreach (var a in args)
        {
            if (sb.Length > 0) sb.Append(' ');
            sb.Append('"');
            int bs = 0;
            foreach (var ch in a)
            {
                if (ch == '\\') { bs++; continue; }
                if (ch == '"') { sb.Append('\\', bs * 2 + 1); sb.Append('"'); }
                else { sb.Append('\\', bs); sb.Append(ch); }
                bs = 0;
            }
            sb.Append('\\', bs * 2);
            sb.Append('"');
        }
        return sb.ToString();
    }

    public static void Log(string msg)
    {
        try { File.AppendAllText(Path.Combine(Local, "window.log"), DateTime.Now.ToString("s") + " " + msg + Environment.NewLine); }
        catch { }
    }
}

/// <summary>Çekirdek süreci: java'yı bulur, başlatır, FLUX_READY satırını bekler.</summary>
class Core
{
    public Process Proc;
    public string Url = "";
    public string Error = "";
    readonly StringBuilder err = new StringBuilder();

    static string FindJava()
    {
        var own = Path.Combine(Program.Home, "runtime", "bin", "java.exe");
        if (File.Exists(own)) return own;
        var jh = Environment.GetEnvironmentVariable("JAVA_HOME");
        if (!string.IsNullOrEmpty(jh) && File.Exists(Path.Combine(jh, "bin", "java.exe"))) return Path.Combine(jh, "bin", "java.exe");
        foreach (var dir in (Environment.GetEnvironmentVariable("PATH") ?? "").Split(';'))
        {
            try { if (dir.Trim().Length > 0 && File.Exists(Path.Combine(dir.Trim(), "java.exe"))) return Path.Combine(dir.Trim(), "java.exe"); }
            catch { }
        }
        // winget/kurulum PATH'i ancak yeniden oturum açınca günceller: bilinen yerlere de bak.
        foreach (var pf in new[] { Environment.GetEnvironmentVariable("ProgramFiles"), Environment.GetEnvironmentVariable("ProgramFiles(x86)") })
        {
            if (string.IsNullOrEmpty(pf)) continue;
            foreach (var vendor in new[] { "Eclipse Adoptium", "Java", "Microsoft", "Zulu", "Amazon Corretto", "BellSoft" })
            {
                var root = Path.Combine(pf, vendor);
                if (!Directory.Exists(root)) continue;
                var found = new List<string>();
                try
                {
                    foreach (var d in Directory.GetDirectories(root))
                        if (File.Exists(Path.Combine(d, "bin", "java.exe"))) found.Add(Path.Combine(d, "bin", "java.exe"));
                }
                catch { }
                found.Sort(StringComparer.OrdinalIgnoreCase);
                if (found.Count > 0) return found[found.Count - 1];
            }
        }
        return null;
    }

    public bool Start(string[] args)
    {
        var java = FindJava();
        if (java == null)
        {
            Error = "Java bulunamadı. Java 21 ya da yenisini kur:\n\nwinget install EclipseAdoptium.Temurin.21.JRE";
            return false;
        }
        var lib = Path.Combine(Program.Home, "lib");
        if (!Directory.Exists(lib)) { Error = "Kurulum eksik: lib klasörü yok (" + lib + ")"; return false; }

        var a = new List<string>
        {
            "-Dstdout.encoding=UTF-8", "-Dstderr.encoding=UTF-8", "-Dfile.encoding=UTF-8", "-Xmx256m",
            "-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", "-Xss512k", "-XX:-UsePerfData",
            "-XX:MinHeapFreeRatio=10", "-XX:MaxHeapFreeRatio=30",
            "-cp", Path.Combine(lib, "*"), "com.flux.music.desktop.MainKt",
            "--web", Path.Combine(Program.Home, "web"),
            "--parent", Process.GetCurrentProcess().Id.ToString(),
        };
        a.AddRange(args);
        var psi = new ProcessStartInfo(java, Program.Quote(a))
        {
            UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = Program.Home,
            RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8,
        };
        try { Proc = Process.Start(psi); }
        catch (Exception e) { Error = "Çekirdek başlatılamadı: " + e.Message; return false; }

        var log = Path.Combine(Program.Local, "core.log");
        try { File.WriteAllText(log, ""); } catch { }
        Proc.ErrorDataReceived += delegate(object s, DataReceivedEventArgs e)
        {
            if (e.Data == null) return;
            lock (err) { if (err.Length < 8000) err.AppendLine(e.Data); }
            try { File.AppendAllText(log, e.Data + Environment.NewLine); } catch { }
        };
        Proc.BeginErrorReadLine();

        string line;
        while ((line = Proc.StandardOutput.ReadLine()) != null)
        {
            if (!line.StartsWith("FLUX_READY ")) continue;
            Url = line.Substring(11).Trim();
            var p = Proc;
            var drain = new Thread(delegate() { try { while (p.StandardOutput.ReadLine() != null) { } } catch { } });
            drain.IsBackground = true;
            drain.Start();
            return true;
        }
        Proc.WaitForExit(3000);
        string tail;
        lock (err) { tail = err.ToString().Trim(); }
        if (tail.Length > 900) tail = tail.Substring(tail.Length - 900);
        Error = "Flux Music çekirdeği başlamadı.\n\n" + tail;
        if (tail.IndexOf("mpv", StringComparison.OrdinalIgnoreCase) >= 0)
            Error += "\n\nmpv kurmak için:\nwinget install mpv-player.mpv-CI.MSVC";
        return false;
    }

    /// <summary>Çekirdeğe köprü çağrısı (POST /fm/ad, gövde JSON dizi).</summary>
    public void Call(string name, int timeoutMs)
    {
        var u = new Uri(Url);
        var q = u.Query.TrimStart('?');
        var tok = "";
        foreach (var kv in q.Split('&')) if (kv.StartsWith("t=")) tok = kv.Substring(2);
        var req = (HttpWebRequest)WebRequest.Create(u.GetLeftPart(UriPartial.Authority) + "/fm/" + name);
        req.Method = "POST";
        req.Proxy = null;
        req.Timeout = timeoutMs;
        req.Headers["X-FM-Token"] = tok;
        req.ContentType = "application/json";
        var body = Encoding.UTF8.GetBytes("[]");
        using (var s = req.GetRequestStream()) s.Write(body, 0, body.Length);
        using (req.GetResponse()) { }
    }

    public void Stop()
    {
        if (Proc == null) return;
        try
        {
            if (!Proc.HasExited)
            {
                try { Call("quit", 2000); } catch { }
                if (!Proc.WaitForExit(4000)) Proc.Kill();
            }
        }
        catch { }
    }
}

class MainForm : Form
{
    readonly string[] args;
    readonly WebView2 web = new WebView2();
    Core core;
    bool closing;
    public bool Relaunch;
    readonly string boundsFile = Path.Combine(Program.Local, "window.txt");

    public MainForm(string[] args)
    {
        this.args = args;
        Text = Program.Title;
        BackColor = Color.FromArgb(5, 5, 5);
        try
        {
            using (var s = Assembly.GetExecutingAssembly().GetManifestResourceStream("flux.ico"))
                if (s != null) Icon = new Icon(s);
        }
        catch { }
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(1280, 820);
        MinimumSize = new Size(480, 420);
        RestoreBounds_();
        web.Dock = DockStyle.Fill;
        web.DefaultBackgroundColor = BackColor;
        Controls.Add(web);
        Shown += async delegate { await Boot(); };
        FormClosing += delegate { closing = true; SaveBounds(); };
        FormClosed += delegate { if (core != null) core.Stop(); };
    }

    [DllImport("dwmapi.dll")]
    static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        // Koyu başlık çubuğu (arayüz siyah). Eski Windows 10'da öznitelik 19, yenilerde 20.
        try
        {
            int on = 1;
            if (DwmSetWindowAttribute(Handle, 20, ref on, 4) != 0) DwmSetWindowAttribute(Handle, 19, ref on, 4);
        }
        catch { }
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == (int)Program.ShowMsg && Program.ShowMsg != 0)
        {
            if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
            Activate();
            BringToFront();
        }
        base.WndProc(ref m);
    }

    // --- pencere yeri -------------------------------------------------------------------------

    void RestoreBounds_()
    {
        try
        {
            var p = File.ReadAllText(boundsFile).Trim().Split(' ');
            var r = new Rectangle(int.Parse(p[0]), int.Parse(p[1]), int.Parse(p[2]), int.Parse(p[3]));
            var visible = false;
            foreach (var s in Screen.AllScreens) if (s.WorkingArea.IntersectsWith(r)) visible = true;
            if (visible && r.Width >= 480 && r.Height >= 420)
            {
                StartPosition = FormStartPosition.Manual;
                Bounds = r;
            }
            if (p.Length > 4 && p[4] == "max") WindowState = FormWindowState.Maximized;
        }
        catch { }
    }

    void SaveBounds()
    {
        try
        {
            var r = WindowState == FormWindowState.Normal ? Bounds : RestoreBounds;
            File.WriteAllText(boundsFile, r.X + " " + r.Y + " " + r.Width + " " + r.Height +
                (WindowState == FormWindowState.Maximized ? " max" : ""));
        }
        catch { }
    }

    // --- açılış -------------------------------------------------------------------------------

    void Fail(string msg)
    {
        Program.Log(msg);
        MessageBox.Show(this, msg, Program.Title, MessageBoxButtons.OK, MessageBoxIcon.Error);
        closing = true;
        Close();
    }

    async Task Boot()
    {
        try
        {
            // Ses mpv'de; sayfadaki sessiz ses (medya tuşları için) kullanıcı dokunmadan da başlayabilsin.
            var opts = new CoreWebView2EnvironmentOptions("--autoplay-policy=no-user-gesture-required --disable-features=msSmartScreenProtection");
            var env = await CoreWebView2Environment.CreateAsync(null, Path.Combine(Program.Local, "webview"), opts);
            await web.EnsureCoreWebView2Async(env);
        }
        catch (Exception e)
        {
            Fail("Pencere açılamadı: Microsoft Edge WebView2 Runtime gerekli.\n\n" +
                "Kur: winget install Microsoft.EdgeWebView2Runtime\n\n" + e.Message);
            return;
        }
        var cw = web.CoreWebView2;
        var st = cw.Settings;
        var dev = Environment.GetEnvironmentVariable("FLUX_DEVTOOLS") == "1";
        // Tarayıcı izi kalmasın: sağ tık menüsü, F5, yakınlaştırma, durum çubuğu yok.
        st.AreDefaultContextMenusEnabled = dev;
        st.AreDevToolsEnabled = dev;
        st.AreBrowserAcceleratorKeysEnabled = dev;
        st.IsStatusBarEnabled = false;
        st.IsZoomControlEnabled = false;
        st.IsSwipeNavigationEnabled = false;
        st.IsPasswordAutosaveEnabled = false;
        st.IsGeneralAutofillEnabled = false;
        st.IsBuiltInErrorPageEnabled = false;
        // Arayüze: Windows medya denetimleri (Media Session) bu pencerede çalışıyor.
        await cw.AddScriptToExecuteOnDocumentCreatedAsync("window.FM_MEDIA = true;");
        // Dış bağlantılar (paylaş, tarayıcıda aç) varsayılan tarayıcıya.
        cw.NewWindowRequested += delegate(object s, CoreWebView2NewWindowRequestedEventArgs e)
        {
            e.Handled = true;
            OpenExternal(e.Uri);
        };
        cw.NavigationStarting += delegate(object s, CoreWebView2NavigationStartingEventArgs e)
        {
            if (core == null || IsOwn(e.Uri)) return;
            e.Cancel = true;
            OpenExternal(e.Uri);
        };
        cw.ProcessFailed += delegate(object s, CoreWebView2ProcessFailedEventArgs e)
        {
            Program.Log("webview süreci: " + e.ProcessFailedKind);
            if (e.ProcessFailedKind == CoreWebView2ProcessFailedKind.RenderProcessExited && core != null) cw.Navigate(core.Url);
        };
        await StartCore();
    }

    bool IsOwn(string uri)
    {
        if (uri.StartsWith("about:") || uri.StartsWith("data:") || uri.StartsWith("blob:")) return true;
        try { return new Uri(uri).GetLeftPart(UriPartial.Authority) == new Uri(core.Url).GetLeftPart(UriPartial.Authority); }
        catch { return false; }
    }

    static void OpenExternal(string uri)
    {
        if (!uri.StartsWith("http://") && !uri.StartsWith("https://")) return;
        try { Process.Start(new ProcessStartInfo(uri) { UseShellExecute = true }); } catch { }
    }

    async Task StartCore()
    {
        var c = new Core();
        var ok = await Task.Run(delegate { return c.Start(args); });
        if (closing) { c.Stop(); return; }
        if (!ok) { Fail(c.Error); return; }
        core = c;
        web.CoreWebView2.Navigate(c.Url);
        var p = c.Proc;
        var watch = new Thread(delegate()
        {
            p.WaitForExit();
            var code = p.ExitCode;
            try { BeginInvoke((MethodInvoker)delegate { CoreExited(c, code); }); } catch { }
        });
        watch.IsBackground = true;
        watch.Start();
    }

    async void CoreExited(Core c, int code)
    {
        if (closing || core != c) return;
        core = null;
        if (code != 42) { closing = true; Close(); return; }
        // Güncelleme kuruldu: yeni dosyaları yerine koy, çekirdeği yeniden aç.
        bool selfChanged = false;
        try { selfChanged = Updates.Apply(); }
        catch (Exception e) { Program.Log("güncelleme uygulanamadı: " + e); }
        if (selfChanged) { Relaunch = true; closing = true; Close(); return; }
        await StartCore();
    }
}

/// <summary>Güncelleme: çekirdeğin update-new/ içine açtığı paketi kurulu klasöre taşır.</summary>
static class Updates
{
    public static void Cleanup()
    {
        try
        {
            foreach (var f in Directory.GetFiles(Program.Home, "*.old"))
                try { File.Delete(f); } catch { }
        }
        catch { }
    }

    static void DeleteDir(string dir)
    {
        // Çekirdek az önce kapandı; dosya kilitleri bir an daha sürebilir.
        for (int i = 0; ; i++)
        {
            try { if (Directory.Exists(dir)) Directory.Delete(dir, true); return; }
            catch { if (i >= 20) throw; Thread.Sleep(250); }
        }
    }

    /// <returns>FluxMusic.exe (ya da yanındaki bir dll) değiştiyse true: pencere yeniden başlamalı.</returns>
    public static bool Apply()
    {
        var src = Path.Combine(Program.Home, "update-new");
        if (!Directory.Exists(src)) return false;
        var self = false;
        foreach (var d in Directory.GetDirectories(src))
        {
            var dest = Path.Combine(Program.Home, Path.GetFileName(d));
            DeleteDir(dest);
            Directory.Move(d, dest);
        }
        foreach (var f in Directory.GetFiles(src))
        {
            var dest = Path.Combine(Program.Home, Path.GetFileName(f));
            if (File.Exists(dest))
            {
                if (SameBytes(f, dest)) { File.Delete(f); continue; }
                try { File.Delete(dest); }
                catch
                {
                    // Çalışan exe/dll silinemez ama adı değiştirilebilir; eskisi sonraki açılışta silinir.
                    File.Move(dest, dest + "." + DateTime.Now.Ticks + ".old");
                    self = true;
                }
            }
            File.Move(f, dest);
        }
        DeleteDir(src);
        Program.Log("güncelleme yerine kondu");
        return self;
    }

    static bool SameBytes(string a, string b)
    {
        try
        {
            var x = File.ReadAllBytes(a);
            var y = File.ReadAllBytes(b);
            if (x.Length != y.Length) return false;
            for (int i = 0; i < x.Length; i++) if (x[i] != y[i]) return false;
            return true;
        }
        catch { return false; }
    }
}

/// <summary>Sistemin kendi "klasör seç" ve "dosya seç" pencereleri. Seçilen yol stdout'a (UTF-8) yazılır.</summary>
static class Pickers
{
    static void Print(string path)
    {
        var o = Console.OpenStandardOutput();
        var b = Encoding.UTF8.GetBytes(path);
        o.Write(b, 0, b.Length);
        o.Flush();
    }

    public static int Image(string title)
    {
        Application.EnableVisualStyles();
        using (var d = new OpenFileDialog())
        {
            d.Title = title;
            d.Filter = "Resim|*.jpg;*.jpeg;*.png;*.webp";
            d.InitialDirectory = Environment.GetFolderPath(Environment.SpecialFolder.MyPictures);
            if (d.ShowDialog() != DialogResult.OK) return 1;
            Print(d.FileName);
            return 0;
        }
    }

    public static int Folder(string title, string start)
    {
        Application.EnableVisualStyles();
        var dlg = (IFileDialog)new FileOpenDialogCom();
        try
        {
            uint opt;
            dlg.GetOptions(out opt);
            dlg.SetOptions(opt | 0x20 /* FOS_PICKFOLDERS */ | 0x40 /* FOS_FORCEFILESYSTEM */);
            if (!string.IsNullOrEmpty(title)) dlg.SetTitle(title);
            if (!string.IsNullOrEmpty(start) && Directory.Exists(start))
            {
                try
                {
                    IShellItem item;
                    var iid = typeof(IShellItem).GUID;
                    SHCreateItemFromParsingName(Path.GetFullPath(start), IntPtr.Zero, ref iid, out item);
                    dlg.SetFolder(item);
                }
                catch { }
            }
            if (dlg.Show(IntPtr.Zero) != 0) return 1;
            IShellItem res;
            dlg.GetResult(out res);
            string path;
            res.GetDisplayName(0x80058000 /* SIGDN_FILESYSPATH */, out path);
            if (string.IsNullOrEmpty(path)) return 1;
            Print(path);
            return 0;
        }
        finally { Marshal.ReleaseComObject(dlg); }
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHCreateItemFromParsingName(string path, IntPtr pbc, ref Guid riid,
        [MarshalAs(UnmanagedType.Interface)] out IShellItem item);

    [ComImport, Guid("DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7")]
    class FileOpenDialogCom { }

    [ComImport, Guid("42f85136-db7e-439c-85f1-e4075d135fc8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IFileDialog
    {
        [PreserveSig] int Show(IntPtr parent);
        void SetFileTypes(uint count, IntPtr specs);
        void SetFileTypeIndex(uint index);
        void GetFileTypeIndex(out uint index);
        void Advise(IntPtr events, out uint cookie);
        void Unadvise(uint cookie);
        void SetOptions(uint fos);
        void GetOptions(out uint fos);
        void SetDefaultFolder(IShellItem item);
        void SetFolder(IShellItem item);
        void GetFolder(out IShellItem item);
        void GetCurrentSelection(out IShellItem item);
        void SetFileName([MarshalAs(UnmanagedType.LPWStr)] string name);
        void GetFileName([MarshalAs(UnmanagedType.LPWStr)] out string name);
        void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string title);
        void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string text);
        void SetFileNameLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void GetResult(out IShellItem item);
    }

    [ComImport, Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItem
    {
        void BindToHandler(IntPtr pbc, ref Guid bhid, ref Guid riid, out IntPtr ppv);
        void GetParent(out IShellItem item);
        void GetDisplayName(uint sigdn, [MarshalAs(UnmanagedType.LPWStr)] out string name);
    }
}
