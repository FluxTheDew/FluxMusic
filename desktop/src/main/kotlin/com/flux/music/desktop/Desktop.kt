package com.flux.music.desktop

import com.flux.music.Logbook
import com.flux.music.Platform
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

/** Masaüstüne özgü yardımcılar: program bulma, klasör seçme penceresi, HLS indirme. */
object Desktop {
    val windows = System.getProperty("os.name").orEmpty().startsWith("Windows", true)

    /** Kurulu klasör (…/lib/x.jar'ın iki üstü); geliştirme sırasında (build/classes) null. */
    val home: File? by lazy {
        runCatching {
            File(Desktop::class.java.protectionDomain.codeSource.location.toURI())
                .takeIf { it.isFile && it.parentFile.name == "lib" }?.parentFile?.parentFile
        }.getOrNull()
    }

    /** Programı PATH'te ara (Windows'ta .exe ile); tam yolu ya da null. */
    fun find(cmd: String): String? {
        val names = if (windows && !cmd.contains('.')) listOf("$cmd.exe") else listOf(cmd)
        for (dir in System.getenv("PATH").orEmpty().split(File.pathSeparator)) {
            if (dir.isBlank()) continue
            for (n in names) File(dir, n).takeIf { it.isFile && it.canExecute() }?.let { return it.absolutePath }
        }
        return null
    }

    private fun has(cmd: String) = find(cmd) != null

    /**
     * Uygulamayla gelen ya da sistemde kurulu yardımcı program (mpv, ffmpeg). Sıra: FLUX_<AD> ortam
     * değişkeni, kurulu klasördeki kopya, PATH, Windows'ta bilinen kurulum yerleri (winget/scoop
     * PATH'i ancak yeniden oturum açınca güncelliyor).
     */
    fun tool(name: String): String? {
        System.getenv("FLUX_" + name.uppercase())?.takeIf { it.isNotBlank() }?.let { return it }
        val exe = if (windows) "$name.exe" else name
        home?.let { h ->
            listOf(File(h, "$name/$exe"), File(h, "bin/$exe"), File(h, exe)).firstOrNull { it.isFile }?.let { return it.absolutePath }
        }
        find(name)?.let { return it }
        if (!windows) return null
        val local = System.getenv("LOCALAPPDATA")?.let { File(it) }
        val user = File(System.getProperty("user.home"))
        val spots = ArrayList<File>()
        local?.let { l ->
            spots += File(l, "Microsoft/WinGet/Links/$exe")
            File(l, "Microsoft/WinGet/Packages").listFiles()?.filter { it.name.contains(name, true) }?.forEach { pkg ->
                pkg.walkTopDown().maxDepth(3).firstOrNull { it.isFile && it.name.equals(exe, true) }?.let { spots += it }
            }
            spots += File(l, "Programs/$name/$exe")
        }
        spots += File(user, "scoop/shims/$exe")
        for (pf in listOf("ProgramFiles", "ProgramFiles(x86)", "ChocolateyInstall")) System.getenv(pf)?.let {
            spots += File(it, "$name/$exe"); spots += File(it, "bin/$exe")
        }
        return spots.firstOrNull { it.isFile }?.absolutePath
    }

    /** Adresi varsayılan tarayıcıda aç. */
    fun openUrl(url: String) {
        val cmd = if (windows) listOf("rundll32", "url.dll,FileProtocolHandler", url) else listOf("xdg-open", url)
        ProcessBuilder(cmd).redirectErrorStream(true).redirectOutput(ProcessBuilder.Redirect.DISCARD).start()
    }

    /** Pencere başlatıcı (FluxMusic.exe) seçme pencerelerini de açar: --pick-folder / --pick-image. */
    private fun launcher(): File? = home?.let { File(it, "FluxMusic.exe") }?.takeIf { it.isFile }

    private fun ask(cmd: List<String>): String? {
        val p = ProcessBuilder(cmd).redirectError(ProcessBuilder.Redirect.DISCARD).start()
        p.outputStream.close()
        val out = p.inputStream.bufferedReader(Charsets.UTF_8).readText().trim().removePrefix("\uFEFF")
        p.waitFor()
        return out.takeIf { p.exitValue() == 0 && it.isNotEmpty() }
    }

    private fun powershell(script: String) = listOf(
        "powershell", "-NoProfile", "-NonInteractive", "-STA", "-ExecutionPolicy", "Bypass", "-Command",
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; $script",
    )

    private fun psq(s: String) = "'" + s.replace("'", "''") + "'"

    private fun pickFolderWindows(title: String, from: String): String? {
        val cmd = launcher()?.let { listOf(it.absolutePath, "--pick-folder", title, from) } ?: powershell(
            "\$d=New-Object System.Windows.Forms.FolderBrowserDialog; \$d.Description=${psq(title)}; \$d.SelectedPath=${psq(from)}; " +
                "if(\$d.ShowDialog() -eq 'OK'){[Console]::Out.Write(\$d.SelectedPath)}",
        )
        return ask(cmd)?.takeIf { File(it).isDirectory }
    }

    private fun pickImageWindows(title: String): File? {
        val cmd = launcher()?.let { listOf(it.absolutePath, "--pick-image", title) } ?: powershell(
            "\$d=New-Object System.Windows.Forms.OpenFileDialog; \$d.Title=${psq(title)}; \$d.Filter='Resim|*.jpg;*.jpeg;*.png;*.webp'; " +
                "if(\$d.ShowDialog() -eq 'OK'){[Console]::Out.Write(\$d.FileName)}",
        )
        return ask(cmd)?.let { File(it) }?.takeIf { it.isFile }
    }

    /**
     * Sistemin kendi "klasör seç" penceresi (KDE: kdialog, diğerleri: zenity).
     * Vazgeçilirse null. Engelleyici: arka planda çağır.
     */
    fun pickFolder(title: String, start: String?): String? {
        val home = System.getProperty("user.home")
        val from = start?.takeIf { File(it).isDirectory } ?: home
        if (windows) return pickFolderWindows(title, from)
        val kde = System.getenv("XDG_CURRENT_DESKTOP").orEmpty().contains("KDE", true)
        val cmd = when {
            kde && has("kdialog") -> listOf("kdialog", "--title", title, "--getexistingdirectory", from)
            has("zenity") -> listOf("zenity", "--file-selection", "--directory", "--title=$title", "--filename=$from/")
            has("kdialog") -> listOf("kdialog", "--title", title, "--getexistingdirectory", from)
            has("yad") -> listOf("yad", "--file", "--directory", "--title=$title", "--filename=$from/")
            else -> throw IOException("klasör seçme penceresi yok: zenity ya da kdialog kur")
        }
        val p = ProcessBuilder(cmd).redirectError(ProcessBuilder.Redirect.DISCARD).start()
        val out = p.inputStream.bufferedReader().readText().trim()
        p.waitFor()
        return out.takeIf { p.exitValue() == 0 && it.isNotEmpty() && File(it).isDirectory }
    }

    /** Resim dosyası seç (liste kapağı). Vazgeçilirse null. */
    fun pickImage(title: String): File? {
        if (windows) return pickImageWindows(title)
        val home = System.getProperty("user.home")
        val kde = System.getenv("XDG_CURRENT_DESKTOP").orEmpty().contains("KDE", true)
        val cmd = when {
            kde && has("kdialog") -> listOf("kdialog", "--title", title, "--getopenfilename", home, "image/jpeg image/png image/webp")
            has("zenity") -> listOf("zenity", "--file-selection", "--title=$title", "--file-filter=Resim | *.jpg *.jpeg *.png *.webp")
            has("kdialog") -> listOf("kdialog", "--title", title, "--getopenfilename", home, "image/jpeg image/png image/webp")
            else -> throw IOException("dosya seçme penceresi yok: zenity ya da kdialog kur")
        }
        val p = ProcessBuilder(cmd).redirectError(ProcessBuilder.Redirect.DISCARD).start()
        val out = p.inputStream.bufferedReader().readText().trim()
        p.waitFor()
        return File(out).takeIf { p.exitValue() == 0 && out.isNotEmpty() && it.isFile }
    }

    /**
     * HLS akışını tek dosyaya indir (yeniden kodlamadan). ffmpeg varsa onunla (ileri sarılabilir
     * düzgün dosya); yoksa parçalar doğrudan birleştirilir (mpv bunu da çalar).
     */
    fun hls(url: String, out: File, progress: (Double) -> Unit) {
        val ffmpeg = tool("ffmpeg")
        if (ffmpeg != null) ffmpegHls(ffmpeg, url, out) else com.flux.music.Hls.concat(url, out, progress)
    }

    private fun ffmpegHls(ffmpeg: String, url: String, out: File) {
        val fmt = when (out.name.removeSuffix(".part").substringAfterLast('.')) {
            "mp3" -> "mp3"; "opus" -> "ogg"; else -> "ipod"
        }
        val p = ProcessBuilder(ffmpeg, "-nostdin", "-loglevel", "error", "-y", "-i", url, "-vn", "-c", "copy", "-f", fmt, out.absolutePath)
            .redirectErrorStream(true).start()
        val log = p.inputStream.bufferedReader().readText()
        try {
            if (!p.waitFor(30, TimeUnit.MINUTES)) { p.destroyForcibly(); throw IOException("ffmpeg zaman aşımı") }
        } catch (e: InterruptedException) {
            p.destroyForcibly(); throw e
        }
        if (p.exitValue() != 0) throw IOException("ffmpeg: " + log.lines().lastOrNull { it.isNotBlank() }.orEmpty().take(200))
    }
}

/**
 * Hesaplara giriş. Giriş sayfası varsayılan tarayıcında açılır (orada zaten
 * girişliysen hemen biter); sen sitenin kendi sayfasında giriş yaparsın.
 * Şifre uygulamaya hiç gelmez: sadece o sitenin oturum çerezleri okunur.
 *
 * - Firefox ailesi (Firefox, Zen, LibreWolf, Floorp…): çerezler profildeki
 *   cookies.sqlite'ın bir kopyasından okunur (tarayıcıya dokunulmaz).
 * - Chrome ailesi varsayılansa (çerezleri şifreli): Chromium uygulamaya ait ayrı
 *   bir profille açılır, çerezler DevTools bağlantısıyla okunur.
 */
object BrowserLogin {
    private val chromes = listOf(
        "chromium", "chromium-browser", "google-chrome-stable", "google-chrome", "brave", "brave-browser",
        "microsoft-edge-stable", "vivaldi-stable", "thorium-browser",
    )
    private val firefoxFamily = Regex("(?i)firefox|zen|librewolf|floorp|waterfox|mullvad|icecat|iceweasel")

    @Volatile var busy: String? = null
        private set
    @Volatile private var cancelled = false

    /** Bekleyen girişten vazgeç. */
    fun cancel() { cancelled = true }

    /** Windows'ta Chromium ailesi PATH'te olmaz: bilinen kurulum yerleri. */
    private fun windowsChromes(): List<File> {
        val roots = listOf("ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA").mapNotNull { System.getenv(it) }
        val rel = listOf(
            "Microsoft/Edge/Application/msedge.exe", "Google/Chrome/Application/chrome.exe",
            "BraveSoftware/Brave-Browser/Application/brave.exe", "Vivaldi/Application/vivaldi.exe",
            "Chromium/Application/chrome.exe", "Thorium/Application/thorium.exe",
        )
        return rel.flatMap { r -> roots.map { File(it, r) } }.filter { it.isFile }
    }

    fun browser(): String? = System.getenv("FLUX_BROWSER")?.takeIf { it.isNotBlank() }
        ?: if (Desktop.windows) windowsChromes().firstOrNull()?.absolutePath else chromes.firstOrNull { Desktop.find(it) != null }

    /** Varsayılan tarayıcının adı (Linux: .desktop adı, ör. zen.desktop; Windows: https ProgId'si, ör. FirefoxURL-…). */
    fun defaultBrowser(): String = runCatching {
        val cmd = if (Desktop.windows) listOf(
            "reg", "query", "HKCU\\Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\UserChoice", "/v", "ProgId",
        ) else listOf("xdg-settings", "get", "default-web-browser")
        val p = ProcessBuilder(cmd).redirectErrorStream(true).start()
        val out = p.inputStream.bufferedReader().readText().trim().also { p.waitFor(3, TimeUnit.SECONDS) }
        if (Desktop.windows) Regex("ProgId\\s+REG_SZ\\s+(\\S+)").find(out)?.groupValues?.get(1).orEmpty() else out
    }.getOrDefault("")

    /**
     * Giriş varsayılan tarayıcıda mı yapılacak (çerezler Firefox ailesinin dosyasından okunur)?
     * Varsayılan Firefox ailesindense ya da Chromium tabanlı hiçbir tarayıcı yoksa evet.
     */
    private fun useFirefox(def: String): Boolean {
        if (firefoxDbs().isEmpty()) return false
        return firefoxFamily.containsMatchIn(def) || browser() == null
    }

    private fun firefoxName(def: String): String {
        val n = def.removeSuffix(".desktop")
        if (!Desktop.windows && firefoxFamily.containsMatchIn(n)) return n
        // Windows'ta ProgId okunaklı değil (FirefoxURL-F0DC…): profil klasöründen ad çıkar.
        val root = firefoxDbs().firstOrNull()?.absolutePath.orEmpty()
        return listOf("zen", "librewolf", "floorp", "waterfox", "firefox").firstOrNull { root.contains(it, true) } ?: "tarayıcı"
    }

    /** Arayüzde göstermek için: giriş nerede açılacak. */
    fun describe(): String {
        val def = defaultBrowser()
        return if (useFirefox(def)) firefoxName(def) else browser()?.let { File(it).name.removeSuffix(".exe") + " (ayrı pencere)" } ?: "yok"
    }

    data class Cookie(val name: String, val value: String, val domain: String)

    /**
     * Giriş sayfasını aç, [done] çerezlerden sonucu çıkarana kadar bekle.
     * Vazgeçilirse ya da 15 dk geçerse null. Engelleyici: arka planda çağır.
     */
    fun <T> run(service: String, url: String, hosts: List<String>, done: (List<Cookie>) -> T?): T? {
        if (busy != null) throw IOException("giriş zaten bekleniyor ($busy)")
        busy = service
        cancelled = false
        try {
            val def = defaultBrowser()
            return if (useFirefox(def)) {
                inDefault(service, url, hosts, def, done)
            } else {
                inWindow(service, url, done)
            }
        } finally {
            busy = null
        }
    }

    /**
     * Giriş penceresi açmadan, kullanıcının tarayıcısındaki güncel çerezlerden sonucu çıkar
     * (Google çerezleri tarayıcıda döndükçe bizdeki kopya eskiyor). Firefox ailesinde çerez dosyası,
     * Chromium'da giriş profili görünmez pencerede açılıp okunur.
     */
    fun <T> peek(service: String, url: String, hosts: List<String>, done: (List<Cookie>) -> T?): T? {
        if (busy != null) return null
        val def = defaultBrowser()
        if (useFirefox(def)) {
            for (db in firefoxDbs()) for (group in readFirefox(db, hosts)) done(group)?.let { return it }
            return null
        }
        val exe = browser() ?: return null
        val profile = File(Platform.dataDir, "browser-$service")
        if (!profile.isDirectory) return null
        File(profile, "DevToolsActivePort").delete()
        val p = ProcessBuilder(
            exe, "--user-data-dir=${profile.absolutePath}", "--remote-debugging-port=0", "--headless=new",
            "--remote-allow-origins=http://127.0.0.1", "--no-first-run", "--no-default-browser-check", url,
        ).redirectErrorStream(true).redirectOutput(ProcessBuilder.Redirect.DISCARD).start()
        var cdp: Cdp? = null
        try {
            val portFile = File(profile, "DevToolsActivePort")
            val until = System.currentTimeMillis() + 15_000
            while (!portFile.isFile || portFile.readLines().size < 2) {
                if (!p.isAlive || System.currentTimeMillis() > until) return null
                Thread.sleep(200)
            }
            val (port, path) = portFile.readLines().let { it[0].trim() to it[1].trim() }
            cdp = Cdp("ws://127.0.0.1:$port$path")
            Thread.sleep(6000) // sayfa yüklensin, Google çerezleri döndürsün
            val arr = cdp.call("Storage.getCookies").optJSONArray("cookies") ?: JSONArray()
            val cookies = (0 until arr.length()).map { arr.getJSONObject(it) }
                .map { Cookie(it.optString("name"), it.optString("value"), it.optString("domain")) }
            runCatching { cdp.call("Browser.close") }
            return done(cookies)
        } catch (e: Exception) {
            return null
        } finally {
            cdp?.close()
            if (p.isAlive) { p.destroy(); p.waitFor(3, TimeUnit.SECONDS); if (p.isAlive) p.destroyForcibly() }
        }
    }

    // --- Firefox ailesi: varsayılan tarayıcı + cookies.sqlite ---------------------------------

    /** Firefox ailesi profillerindeki çerez dosyaları (XDG ve eski konumlar, flatpak). */
    private fun firefoxDbs(): List<File> {
        val home = File(System.getProperty("user.home"))
        val cfg = System.getenv("XDG_CONFIG_HOME")?.let { File(it) } ?: File(home, ".config")
        val appdata = System.getenv("APPDATA")?.takeIf { Desktop.windows }?.let { File(it) }
        val roots = if (appdata != null) listOf(
            // Windows: %APPDATA%\<tarayıcı>\Profiles\<profil>\cookies.sqlite
            File(appdata, "zen"), File(appdata, "Mozilla/Firefox"), File(appdata, "librewolf"), File(appdata, "Floorp"),
            File(appdata, "Waterfox"), File(appdata, "Mullvad/MullvadBrowser"),
        ) else listOf(
            File(cfg, "zen"), File(home, ".zen"), File(cfg, "mozilla/firefox"), File(home, ".mozilla/firefox"),
            File(cfg, "librewolf"), File(home, ".librewolf"), File(cfg, "floorp"), File(home, ".floorp"),
            File(home, ".waterfox"), File(home, "snap/firefox/common/.mozilla/firefox"),
        ) + (File(home, ".var/app").listFiles()?.flatMap { app ->
            listOf(File(app, ".mozilla/firefox"), File(app, ".zen"), File(app, "config/zen"), File(app, ".librewolf"))
        } ?: emptyList())
        return roots.filter { it.isDirectory }.flatMap { r ->
            r.walkTopDown().maxDepth(3).filter { it.name == "cookies.sqlite" && it.isFile }.toList()
        }.distinctBy { it.canonicalPath }
    }

    private fun <T> inDefault(service: String, url: String, hosts: List<String>, def: String, done: (List<Cookie>) -> T?): T? {
        Desktop.openUrl(url)
        Logbook.add("SYS", "$service girişi: ${firefoxName(def)} tarayıcısında açıldı")
        val deadline = System.currentTimeMillis() + 15 * 60_000
        while (!cancelled && System.currentTimeMillis() < deadline) {
            for (db in firefoxDbs()) {
                // Her kapsayıcı (container) ayrı oturum: hepsini ayrı dene, gizli pencereleri alma.
                for (group in readFirefox(db, hosts)) done(group)?.let { return it }
            }
            Thread.sleep(2000)
        }
        Logbook.add("SYS", "$service girişi " + if (cancelled) "iptal edildi" else "zaman aşımına uğradı")
        return null
    }

    /** cookies.sqlite'ın kopyasından (tarayıcı kilitli tutuyor) istenen sitelerin çerezleri. */
    private fun readFirefox(db: File, hosts: List<String>): Collection<List<Cookie>> {
        val tmp = java.nio.file.Files.createTempDirectory("flux-ck").toFile()
        try {
            db.copyTo(File(tmp, "c.sqlite"))
            File(db.path + "-wal").takeIf { it.isFile }?.copyTo(File(tmp, "c.sqlite-wal"))
            val out = LinkedHashMap<String, MutableList<Cookie>>()
            java.sql.DriverManager.getConnection("jdbc:sqlite:" + File(tmp, "c.sqlite").absolutePath).use { c ->
                val q = "SELECT name, value, host, originAttributes FROM moz_cookies WHERE " +
                    hosts.joinToString(" OR ") { "host = ? OR host = ?" } + " ORDER BY lastAccessed"
                c.prepareStatement(q).use { st ->
                    var i = 1
                    for (h in hosts) { st.setString(i++, h); st.setString(i++, ".$h") }
                    st.executeQuery().use { rs ->
                        while (rs.next()) {
                            val oa = rs.getString(4).orEmpty()
                            if (oa.contains("privateBrowsingId")) continue
                            out.getOrPut(oa) { ArrayList() }.add(Cookie(rs.getString(1), rs.getString(2), rs.getString(3)))
                        }
                    }
                }
            }
            return out.values
        } catch (e: Exception) {
            return emptyList()
        } finally {
            tmp.deleteRecursively()
        }
    }

    // --- Chrome ailesi: ayrı pencere + DevTools ---------------------------------------------

    private fun <T> inWindow(service: String, url: String, done: (List<Cookie>) -> T?): T? {
        val exe = browser() ?: throw IOException(
            "varsayılan tarayıcının çerezleri okunamıyor ve Chromium tabanlı bir tarayıcı da yok. " +
                "Firefox/Zen'i varsayılan yap ya da Chromium tabanlı bir tarayıcı (Edge, Chrome, Brave) kur."
        )
        val profile = File(Platform.dataDir, "browser-$service").apply { mkdirs() }
        File(profile, "DevToolsActivePort").delete()
        val p = ProcessBuilder(
            exe, "--user-data-dir=${profile.absolutePath}", "--remote-debugging-port=0",
            "--remote-allow-origins=http://127.0.0.1", "--no-first-run", "--no-default-browser-check",
            "--disable-features=Translate", "--window-size=520,760", "--app=$url",
        ).redirectErrorStream(true).redirectOutput(ProcessBuilder.Redirect.DISCARD).start()
        Logbook.add("SYS", "$service girişi: ${File(exe).name} penceresi açıldı")
        var cdp: Cdp? = null
        try {
            val portFile = File(profile, "DevToolsActivePort")
            val until = System.currentTimeMillis() + 20_000
            while (!portFile.isFile || portFile.readLines().size < 2) {
                if (!p.isAlive) throw IOException("tarayıcı açılamadı (zaten aynı profille açık olabilir)")
                if (System.currentTimeMillis() > until) throw IOException("tarayıcıya bağlanılamadı")
                Thread.sleep(200)
            }
            val (port, path) = portFile.readLines().let { it[0].trim() to it[1].trim() }
            cdp = Cdp("ws://127.0.0.1:$port$path")
            val deadline = System.currentTimeMillis() + 15 * 60_000
            while (p.isAlive && !cancelled && System.currentTimeMillis() < deadline) {
                Thread.sleep(1200)
                val r = runCatching { cdp.call("Storage.getCookies") }.getOrNull() ?: continue
                val arr = r.optJSONArray("cookies") ?: JSONArray()
                val cookies = (0 until arr.length()).map { arr.getJSONObject(it) }
                    .map { Cookie(it.optString("name"), it.optString("value"), it.optString("domain")) }
                done(cookies)?.let { result ->
                    runCatching { cdp.call("Browser.close") }
                    return result
                }
            }
            Logbook.add("SYS", "$service girişi tamamlanmadı")
            return null
        } finally {
            cdp?.close()
            if (p.isAlive) { p.destroy(); p.waitFor(3, TimeUnit.SECONDS); if (p.isAlive) p.destroyForcibly() }
        }
    }

    /** Çıkışta o servisin tarayıcı profilini sil (oturum çerezleri gitsin). */
    fun forget(service: String) {
        File(Platform.dataDir, "browser-$service").deleteRecursively()
    }

    /** Asgari Chrome DevTools Protocol istemcisi (OkHttp WebSocket). */
    private class Cdp(url: String) : WebSocketListener() {
        private val ids = AtomicInteger()
        private val waiting = ConcurrentHashMap<Int, CompletableFuture<JSONObject>>()
        private val open = CompletableFuture<Unit>()
        private val ws: WebSocket = okhttp3.OkHttpClient().newWebSocket(Request.Builder().url(url).build(), this)

        init { open.get(10, TimeUnit.SECONDS) }

        override fun onOpen(webSocket: WebSocket, response: Response) { open.complete(Unit) }
        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            open.completeExceptionally(t)
            waiting.values.forEach { it.completeExceptionally(t) }
        }
        override fun onMessage(webSocket: WebSocket, text: String) {
            val o = JSONObject(text)
            if (!o.has("id")) return
            val f = waiting.remove(o.getInt("id")) ?: return
            if (o.has("error")) f.completeExceptionally(IOException(o.getJSONObject("error").optString("message")))
            else f.complete(o.optJSONObject("result") ?: JSONObject())
        }

        fun call(method: String, params: JSONObject = JSONObject()): JSONObject {
            val id = ids.incrementAndGet()
            val f = CompletableFuture<JSONObject>()
            waiting[id] = f
            ws.send(JSONObject().put("id", id).put("method", method).put("params", params).toString())
            return f.get(5, TimeUnit.SECONDS)
        }

        fun close() { ws.cancel() }
    }
}
