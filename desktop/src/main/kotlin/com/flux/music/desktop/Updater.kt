package com.flux.music.desktop

import com.flux.music.Logbook
import com.flux.music.Net
import okhttp3.Request
import org.json.JSONObject
import java.io.File
import java.io.IOException
import kotlin.concurrent.thread

/*
 * Masaüstü güncelleme: GitHub Releases'taki son sürümde bu sistemin paketi varsa indirir ve
 * çekirdeği 42 koduyla kapatır; pencere başlatıcı bunu görüp yenisini açar. Kitaplık ayrı
 * klasörde, dokunulmaz.
 * - Linux (FluxTube-Music-linux.tar.gz): <kurulum>/.update içine açılır, çekirdek kapanırken
 *   lib/, bin/, web/, share/ üstüne konur (çalışırken jar'lar değiştirilmez).
 * - Ayarlarda "otomatik güncelle" açıksa (varsayılan) yeni sürüm kendiliğinden indirilir.
 * - Windows (FluxTube-Music-windows.zip): çalışan dosyaların üstüne yazılamadığı için paket
 *   kurulu klasördeki update-new/ içine açılır; çekirdek kapanınca FluxMusic.exe yerine taşır.
 */
object Updater {
    private const val API = "https://api.github.com/repos/FluxTheDew/FluxMusic/releases/latest"
    private val ASSET = if (Desktop.windows) "FluxTube-Music-windows.zip" else "FluxTube-Music-linux.tar.gz"
    const val RESTART = 42
    private const val STAGE = ".update"

    @Volatile var phase = "idle" // idle | checking | latest | available | downloading | installing | ready | error
    @Volatile var latest = ""
    @Volatile var notes = ""
    @Volatile var progress = 0.0
    @Volatile var error: String? = null
    @Volatile private var url = ""
    /** Son kurulum kendiliğinden yapıldı: arayüz yeniden başlatmayı kullanıcıya bırakır. */
    @Volatile var auto = false

    lateinit var current: String

    private val home: File? get() = Desktop.home

    /** Kurulu klasöre yazılabiliyor mu (Windows'ta File.canWrite klasörler için hep true döner: dene). */
    private fun writable(dir: File): Boolean = if (!Desktop.windows) dir.canWrite() else runCatching {
        File(dir, ".flux-write-test").run { writeText("x"); delete() }
    }.getOrDefault(false)

    fun newer(tag: String, cur: String): Boolean {
        if (cur == "dev") return false
        fun parts(v: String) = v.trimStart('v', 'V').split('.', '-').map { it.toIntOrNull() ?: 0 }
        val a = parts(tag); val b = parts(cur)
        for (i in 0 until maxOf(a.size, b.size)) {
            val x = a.getOrElse(i) { 0 }; val y = b.getOrElse(i) { 0 }
            if (x != y) return x > y
        }
        return false
    }

    fun json(): JSONObject = JSONObject().put("phase", phase).put("current", current).put("latest", latest)
        .put("notes", notes).put("progress", progress).put("error", error ?: JSONObject.NULL)
        .put("canInstall", home?.let { writable(it) } == true).put("auto", auto)

    private val autoOn get() = com.flux.music.Prefs.get("autoUpdate") == "true" && current != "dev" && home?.let { writable(it) } == true

    /** Otomatik güncelleme: açılıştan biraz sonra ve 6 saatte bir kontrol; yeni sürüm varsa indirip kurar. */
    fun startAuto() {
        thread(isDaemon = true, name = "update-auto") {
            Thread.sleep(8_000)
            while (true) {
                if (autoOn && phase in setOf("idle", "latest", "error") && com.flux.music.Net.online()) check()
                Thread.sleep(6 * 3600_000L)
            }
        }
    }

    fun check() {
        if (phase in setOf("checking", "downloading", "installing", "ready")) return
        phase = "checking"; error = null
        thread(isDaemon = true, name = "update-check") {
            try {
                val o = Net.client.newCall(Request.Builder().url(API).header("Accept", "application/vnd.github+json")
                    .header("User-Agent", "FluxTube-Music").build()).execute().use { r ->
                    if (!r.isSuccessful) throw IOException("GitHub HTTP ${r.code}")
                    JSONObject(r.body!!.string())
                }
                latest = o.optString("tag_name")
                notes = o.optString("body").lineSequence().filterNot { it.startsWith("**İndir") }.joinToString("\n").trim()
                url = ""
                val assets = o.optJSONArray("assets")
                if (assets != null) for (i in 0 until assets.length()) assets.getJSONObject(i).let {
                    if (it.optString("name") == ASSET) url = it.optString("browser_download_url")
                }
                phase = if (url.isNotEmpty() && newer(latest, current)) "available" else "latest"
                if (phase == "available" && autoOn) { Logbook.add("SYS", "yeni sürüm $latest ▸ otomatik indiriliyor"); install(auto = true) }
            } catch (e: Exception) {
                error = e.message ?: e.javaClass.simpleName; phase = "error"
            }
        }
    }

    fun install(auto: Boolean = false) {
        if (phase != "available" && phase != "error") return
        this.auto = auto
        val dir = home
        if (dir == null || !writable(dir)) { error = "kurulu klasöre yazılamıyor; yeni sürümü elle indir"; phase = "error"; return }
        if (url.isEmpty()) return check()
        phase = "downloading"; progress = 0.0; error = null
        thread(isDaemon = true, name = "update-install") {
            val tmp = kotlin.io.path.createTempDirectory("flux-upd").toFile()
            try {
                val tar = File(tmp, ASSET)
                Net.client.newCall(Request.Builder().url(url).header("User-Agent", "FluxTube-Music").build()).execute().use { r ->
                    if (!r.isSuccessful) throw IOException("indirme HTTP ${r.code}")
                    val total = r.body!!.contentLength()
                    tar.outputStream().use { out ->
                        r.body!!.byteStream().use { inp ->
                            val buf = ByteArray(64 * 1024); var got = 0L
                            while (true) {
                                val n = inp.read(buf); if (n < 0) break
                                out.write(buf, 0, n); got += n
                                if (total > 0) progress = got.toDouble() / total
                            }
                        }
                    }
                }
                phase = "installing"
                if (Desktop.windows) stage(tar, dir) else stageLinux(tar, dir)
                phase = "ready"
                Logbook.add("SYS", "güncelleme $latest kuruldu" + if (auto) " ▸ yeniden başlatınca geçer" else " ▸ yeniden başlatılıyor")
            } catch (e: Exception) {
                error = e.message ?: e.javaClass.simpleName; phase = "error"
            } finally {
                tmp.deleteRecursively()
            }
        }
    }

    /**
     * İndirilen paketi kurulu klasörün yanında bekletir (<kurulum>/.update). Çalışan uygulamanın
     * dosyalarına dokunulmaz: değiştirilen jar'lar açık oturumu bozar. Uygulama kapanırken
     * [applyStaged] yerine koyar; yeniden başlatınca ya da bir sonraki açılışta yeni sürüm gelir.
     */
    fun stageLinux(tar: File, dir: File) {
        val st = File(dir, STAGE)
        st.deleteRecursively()
        st.mkdirs()
        val p = ProcessBuilder("tar", "-xzf", tar.absolutePath, "-C", st.absolutePath).redirectErrorStream(true).start()
        val msg = p.inputStream.bufferedReader().readText()
        if (p.waitFor() != 0) { st.deleteRecursively(); throw IOException("açılamadı: $msg") }
        val root = st.listFiles()?.singleOrNull { it.isDirectory }
        if (root == null || !File(root, "lib").isDirectory || !File(root, "bin/fluxtube-desktop").isFile) {
            st.deleteRecursively(); throw IOException("paket bozuk")
        }
    }

    /** Bekleyen güncellemeyi kur (eski lib/ ve web/ silinir). Kapanırken çağrılır. */
    fun applyStaged(target: File? = home) {
        val dir = target ?: return
        val st = File(dir, STAGE)
        val root = st.listFiles()?.singleOrNull { it.isDirectory } ?: return
        try {
            for (d in listOf("lib", "web")) File(dir, d).deleteRecursively()
            root.copyRecursively(dir, overwrite = true)
            File(dir, "bin").listFiles()?.forEach { it.setExecutable(true) }
            File(dir, "install.sh").setExecutable(true)
        } finally {
            st.deleteRecursively()
        }
    }

    /** Windows: zip'i kurulu klasördeki update-new/ içine aç; yerine taşımayı FluxMusic.exe yapar. */
    fun stage(zip: File, dir: File) {
        val stage = File(dir, "update-new")
        stage.deleteRecursively()
        val base = stage.canonicalPath + File.separator
        java.util.zip.ZipFile(zip).use { z ->
            for (e in z.entries()) {
                // Paket tek bir üst klasörle gelir (FluxMusic/…): onu at.
                val rel = e.name.replace('\\', '/').substringAfter('/', "")
                if (rel.isEmpty()) continue
                val out = File(stage, rel)
                if (!out.canonicalPath.startsWith(base)) throw IOException("paket bozuk: ${e.name}")
                if (e.isDirectory) { out.mkdirs(); continue }
                out.parentFile.mkdirs()
                z.getInputStream(e).use { i -> out.outputStream().use { o -> i.copyTo(o) } }
            }
        }
        if (!File(stage, "lib").isDirectory || !File(stage, "FluxMusic.exe").isFile) {
            stage.deleteRecursively()
            throw IOException("paket bozuk")
        }
    }

    /** Pencere başlatıcı 42 kodunu görünce çekirdeği yeniden açıp sayfayı yükler. */
    fun restart() {
        thread { Thread.sleep(300); System.exit(RESTART) }
    }
}
