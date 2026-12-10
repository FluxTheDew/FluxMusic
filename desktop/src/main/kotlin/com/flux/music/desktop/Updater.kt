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
 * - Linux (FluxTube-Music-linux.tar.gz): kurulu klasörün (lib/, bin/, web/, share/) üstüne açılır.
 * - Windows (FluxTube-Music-windows.zip): çalışan dosyaların üstüne yazılamadığı için paket
 *   kurulu klasördeki update-new/ içine açılır; çekirdek kapanınca FluxMusic.exe yerine taşır.
 */
object Updater {
    private const val API = "https://api.github.com/repos/FluxTheDew/FluxtubeMusic/releases/latest"
    private val ASSET = if (Desktop.windows) "FluxTube-Music-windows.zip" else "FluxTube-Music-linux.tar.gz"
    const val RESTART = 42

    @Volatile var phase = "idle" // idle | checking | latest | available | downloading | installing | ready | error
    @Volatile var latest = ""
    @Volatile var notes = ""
    @Volatile var progress = 0.0
    @Volatile var error: String? = null
    @Volatile private var url = ""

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
        .put("canInstall", home?.let { writable(it) } == true)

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
            } catch (e: Exception) {
                error = e.message ?: e.javaClass.simpleName; phase = "error"
            }
        }
    }

    fun install() {
        if (phase != "available" && phase != "error") return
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
                if (Desktop.windows) stage(tar, dir) else apply(tar, dir)
                phase = "ready"
                Logbook.add("SYS", "güncelleme $latest kuruldu ▸ yeniden başlatılıyor")
            } catch (e: Exception) {
                error = e.message ?: e.javaClass.simpleName; phase = "error"
            } finally {
                tmp.deleteRecursively()
            }
        }
    }

    /** İndirilen paketi kurulu klasörün üstüne aç (eski lib/ ve web/ silinir). */
    fun apply(tar: File, dir: File) {
        val x = kotlin.io.path.createTempDirectory("flux-x").toFile()
        try {
            val p = ProcessBuilder("tar", "-xzf", tar.absolutePath, "-C", x.absolutePath).redirectErrorStream(true).start()
            val msg = p.inputStream.bufferedReader().readText()
            if (p.waitFor() != 0) throw IOException("açılamadı: $msg")
            val root = x.listFiles()?.singleOrNull { it.isDirectory } ?: throw IOException("paket boş")
            if (!File(root, "lib").isDirectory || !File(root, "bin/fluxtube-desktop").isFile) throw IOException("paket bozuk")
            for (d in listOf("lib", "web")) File(dir, d).deleteRecursively()
            root.copyRecursively(dir, overwrite = true)
            File(dir, "bin").listFiles()?.forEach { it.setExecutable(true) }
            File(dir, "install.sh").setExecutable(true)
        } finally {
            x.deleteRecursively()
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
