package com.flux.music

import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.util.concurrent.Executors
import java.util.concurrent.Future

/**
 * İndirme kuyruğu. Ses akışını parça parça (Range) indirir, kapağı da yanına
 * kaydeder: indirilen şarkı internetsiz kapağıyla birlikte çalar.
 * İndirme sürerken ön plan servisi (DownloadService) uygulama kapansa da devam eder.
 */
object Downloads {
    class Job(val id: String, val title: String) {
        @Volatile var state = "wait" // wait | run | done | error
        @Volatile var progress = 0.0
        @Volatile var error: String? = null
        @Volatile var future: Future<*>? = null
    }

    private val jobs = LinkedHashMap<String, Job>()
    private val pool = Executors.newFixedThreadPool(2)
    private const val CHUNK = 1L shl 20 // 1 MB

    @Volatile var rev = 0L
        private set


    @Synchronized
    fun enqueue(ids: List<String>): Int {
        var n = 0
        for (id in ids) {
            val s = Library.get(id) ?: continue
            if (!s.isRemote || s.offline) continue
            val old = jobs[id]
            if (old != null && (old.state == "wait" || old.state == "run")) continue
            val job = Job(id, s.title)
            jobs.remove(id)
            jobs[id] = job
            job.future = pool.submit { run(job) }
            n++
        }
        if (n > 0) {
            rev++
            Platform.onDownloadsActive()
        }
        return n
    }

    @Synchronized
    fun cancelAll() {
        for (j in jobs.values) if (j.state == "wait" || j.state == "run") {
            j.future?.cancel(true)
            j.state = "error"; j.error = "iptal"
        }
        rev++
    }

    @Synchronized
    fun clearFinished() {
        jobs.values.removeAll { it.state == "done" || it.state == "error" }
        rev++
    }

    @Synchronized
    fun active(): Int = jobs.values.count { it.state == "wait" || it.state == "run" }

    @Synchronized
    fun state(id: String): String? = jobs[id]?.state

    @Synchronized
    fun json(): JSONArray {
        val a = JSONArray()
        for (j in jobs.values.toList().asReversed()) a.put(
            JSONObject().put("id", j.id).put("title", j.title).put("state", j.state)
                .put("progress", j.progress).put("error", j.error ?: JSONObject.NULL)
        )
        return a
    }

    @Synchronized
    fun summary(): Pair<Int, Int> {
        val total = jobs.values.count { it.state != "error" }
        val done = jobs.values.count { it.state == "done" }
        return done to total
    }

    private fun run(job: Job) {
        job.state = "run"; rev++
        try {
            val s = Library.get(job.id) ?: throw IOException("şarkı yok")
            if (Prefs.get("dlWifiOnly") == "true" && !Net.unmetered()) throw IOException("Wi-Fi bekleniyor")
            val base = fileBase(s)
            val dest: File
            // SoundCloud'da burada tam inmeyen parça: aynı şarkı YouTube'dan.
            // HLS'yi dosyaya indirecek araç yoksa o da YouTube'dan.
            val scSt = if (s.isSc) try { Sc.stream(s.scId).takeIf { !it.hls || Platform.downloadHls != null } } catch (e: Sc.Limited) { null } else null
            if (scSt != null) {
                val st = scSt
                dest = File(Library.musicDir, "$base.${st.suffix}")
                val part = File(Library.musicDir, "$base.${st.suffix}.part")
                if (st.hls) {
                    val hls = Platform.downloadHls ?: throw IOException("bu parça sadece HLS akışı veriyor (ffmpeg gerekli)")
                    part.delete()
                    hls(st.url, part) { job.progress = it }
                } else fetch(st.url, part, job)
                dest.delete()
                if (!part.renameTo(dest)) throw IOException("dosya taşınamadı")
                Logbook.add("DL", "${s.title} ▸ indirildi (${dest.length() / 1024} KB, SoundCloud)")
            } else {
                val vid = if (s.isSc) ScYt.videoFor(s) else s.videoId
                val pick = try {
                    Yt.audio(vid)
                } catch (e: Exception) {
                    Yt.forget(vid)
                    Yt.audio(vid)
                }
                dest = File(Library.musicDir, "$base.${pick.suffix}")
                val part = File(Library.musicDir, "$base.${pick.suffix}.part")
                fetch(pick.url, part, job)
                dest.delete()
                if (!part.renameTo(dest)) throw IOException("dosya taşınamadı")
                Logbook.add("DL", "${s.title} ▸ indirildi (${dest.length() / 1024} KB, ${pick.bitrate / 1000} kbps)")
            }
            saveArt(s)
            Library.setFile(s.id, dest.absolutePath)
            job.progress = 1.0
            job.state = "done"
        } catch (e: InterruptedException) {
            job.state = "error"; job.error = "iptal"
        } catch (e: Exception) {
            job.state = "error"
            job.error = e.message ?: e.javaClass.simpleName
            Logbook.add("ERR", "${job.title} indirilemedi: ${job.error}")
        } finally {
            rev++
        }
    }

    /** Parça parça indir; yarıda kalan .part dosyası kaldığı yerden devam eder. */
    private fun fetch(url: String, part: File, job: Job, http: okhttp3.OkHttpClient = Net.client) {
        RandomAccessFile(part, "rw").use { out ->
            var pos = out.length()
            out.seek(pos)
            var total = -1L
            while (total < 0 || pos < total) {
                if (Thread.currentThread().isInterrupted) throw InterruptedException()
                val end = pos + CHUNK - 1
                val req = okhttp3.Request.Builder().url(url)
                    .header("User-Agent", Net.UA)
                    .header("Range", "bytes=$pos-$end")
                    .apply { Net.streamHeaders.forEach { (k, v) -> header(k, v) } }
                    .build()
                http.newCall(req).execute().use { r ->
                    if (r.code == 416) { total = pos; return@use }
                    if (r.code != 206 && r.code != 200) throw IOException("HTTP ${r.code}")
                    if (r.code == 200 && pos > 0) {
                        // Sunucu aralığı yok saydı: baştan.
                        out.setLength(0); out.seek(0); pos = 0
                    }
                    val cr = r.header("Content-Range")
                    total = cr?.substringAfterLast('/')?.toLongOrNull()
                        ?: if (r.code == 200) (r.body?.contentLength() ?: -1L) else total
                    val body = r.body ?: throw IOException("boş yanıt")
                    body.byteStream().use { inp ->
                        val buf = ByteArray(32 * 1024)
                        while (true) {
                            val n = inp.read(buf)
                            if (n < 0) break
                            out.write(buf, 0, n)
                            pos += n
                            if (total > 0) job.progress = pos.toDouble() / total
                        }
                    }
                    if (r.code == 200) total = pos
                }
            }
        }
    }

    /**
     * Dosya adı: "Sanatçı - Başlık [kimlik]" (klasörde okunur olsun; kimlik aynı adlı
     * şarkılar çakışmasın diye). Dosya sistemlerinin sevmediği karakterler atılır.
     */
    private fun fileBase(s: Song): String {
        val clean = { t: String -> t.replace(Regex("[\\\\/:*?\"<>|\\x00-\\x1f]"), " ").replace(Regex("\\s+"), " ").trim().trimEnd('.') }
        val name = listOf(clean(s.artist), clean(s.title)).filter { it.isNotEmpty() }.joinToString(" - ").take(150)
        val key = if (s.isSc) "sc" + s.scId else s.videoId
        return if (name.isEmpty()) key else "$name [$key]"
    }

    /** Kapağı indirilen şarkının yanına kaydet (zaten varsa dokunma). */
    fun saveArt(s: Song) {
        val f = Library.artFile(s.id)
        if (f.exists() && f.length() > 0) return
        if (!s.isYt) {
            if (s.thumb.isEmpty()) return
            runCatching {
                Net.client.newCall(okhttp3.Request.Builder().url(s.thumb).header("User-Agent", Net.UA).build()).execute().use { r ->
                    val bytes = r.body?.bytes()
                    if (r.isSuccessful && bytes != null && bytes.isNotEmpty()) {
                        val tmp = File(f.parentFile, f.name + ".tmp"); tmp.writeBytes(bytes); moveOver(tmp, f)
                    }
                }
            }
            return
        }
        // Kare albüm kapağı; yoksa büyük 16:9 (hq720), o da yoksa mqdefault.
        val urls = (if (Yt.isSquare(s.thumb)) listOf(s.thumb) else emptyList()) +
            listOf("https://i.ytimg.com/vi/${s.videoId}/hq720.jpg", Yt.fixThumb(s.thumb), Yt.videoThumb(s.videoId))
                .filter { it.isNotEmpty() }.distinct()
        for (u in urls) try {
            Net.client.newCall(okhttp3.Request.Builder().url(u).header("User-Agent", Net.UA).build()).execute().use { r ->
                if (!r.isSuccessful) return@use
                val bytes = r.body?.bytes() ?: return@use
                if (bytes.isEmpty()) return@use
                val tmp = File(f.parentFile, f.name + ".tmp")
                tmp.writeBytes(bytes)
                moveOver(tmp, f)
                return
            }
        } catch (_: Exception) { /* sıradakini dene */ }
    }
}
