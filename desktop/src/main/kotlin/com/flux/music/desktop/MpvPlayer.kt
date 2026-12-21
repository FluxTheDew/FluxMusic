package com.flux.music.desktop

import com.flux.music.Library
import com.flux.music.Logbook
import com.flux.music.Net
import com.flux.music.Platform
import com.flux.music.Prefs
import com.flux.music.QueueHost
import com.flux.music.Song
import com.flux.music.Suggestions
import com.flux.music.Sc
import com.flux.music.ScYt
import com.flux.music.Yt
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.StandardProtocolFamily
import java.net.UnixDomainSocketAddress
import java.nio.ByteBuffer
import java.nio.channels.AsynchronousFileChannel
import java.nio.channels.Channels
import java.nio.channels.SocketChannel
import java.nio.file.StandardOpenOption
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * Masaüstü oynatıcısı: sıra mantığı Android'deki ExoPlayer davranışıyla aynı, sesi mpv
 * çalıyor (JSON IPC). Sıraya dokunan her şey "player" iş parçacığında çalışır.
 * Durum değerleri Media3 ile aynı: 1 boşta, 2 yükleniyor, 3 hazır, 4 bitti;
 * tekrar 0 kapalı, 1 tek şarkı, 2 tüm sıra.
 */
class MpvPlayer(private val ipcPath: String) : QueueHost {
    private val exec = Executors.newSingleThreadScheduledExecutor { r -> Thread(r, "player").apply { isDaemon = true } }

    // --- sadece player iş parçacığında ---
    private val items = ArrayList<String>()
    private var index = -1
    private var want = false
    private var state = 1
    private var repeat = 0
    private var nextAdds = 0
    private var loadToken = 0
    private var pendingSeekMs = 0L
    private var errorsInRow = 0
    /** Üst üste başarısız deneme sayısı (şarkı başına). */
    private val retried = HashMap<String, Int>()
    /** mpv listesine önceden eklenmiş sıradaki şarkı; bitince mpv ona kesintisiz geçer. */
    private var preId: String? = null
    private var preBusy = false
    private var preAfter = 0L

    // --- mpv'den gelen, her yerden okunur ---
    @Volatile private var paused = true
    @Volatile private var posMs = 0L
    @Volatile private var durMs = 0L

    /** Arayüzün okuduğu durum ve sıra (player iş parçacığında hazırlanır). */
    @Volatile var snapshot: JSONObject = JSONObject().put("ready", false)
        private set
    @Volatile var queueIds: List<String> = emptyList()
        private set
    @Volatile var qrev = 0L
        private set

    val suggestions = Suggestions(this)

    private lateinit var proc: Process
    private lateinit var ipc: Ipc
    private val pidFile get() = File(Platform.dataDir, "mpv.pid")
    private val queueFile get() = File(Platform.dataDir, "queue.json")

    // --- QueueHost (öneri motoru) ---
    override fun ids(): List<String> = items.toList()
    override fun currentId(): String? = items.getOrNull(index)
    override fun hasNext(): Boolean = index + 1 < items.size
    override fun repeatOff(): Boolean = repeat == 0
    override fun ended(): Boolean = state == 4
    override fun append(song: Song, startNow: Boolean) {
        items.add(song.id)
        changed()
        if (startNow) { want = true; load(items.size - 1) }
    }
    override fun post(block: () -> Unit) {
        exec.execute { runCatching(block).onFailure { Logbook.add("ERR", "oynatıcı: ${it.message}") } }
    }

    // --- başlat ---

    /**
     * Önceki oturumdan kalan mpv'leri kapat: çekirdek sert kapanırsa (SIGKILL, çökme) mpv
     * sahipsiz kalıp hem bellek tutuyor hem de bazen ses çalmaya devam ediyordu. Soket adı
     * fluxtube-mpv-<çekirdek pid>.sock; o pid artık yaşamıyorsa mpv yetimdir.
     */
    private fun killOrphans() = runCatching {
        // Windows başka süreçlerin komut satırını vermiyor: son açtığımız mpv'nin pid'i dosyada.
        runCatching {
            val (pid, started) = pidFile.readText().trim().split(' ').let { it[0].toLong() to it.getOrElse(1) { "" } }
            ProcessHandle.of(pid).ifPresent { ph ->
                val exe = ph.info().command().orElse("").replace('\\', '/').substringAfterLast('/').lowercase()
                val same = ph.info().startInstant().map { it.toEpochMilli().toString() }.orElse("") == started
                if (ph.isAlive && same && exe.startsWith("mpv")) {
                    ph.destroy()
                    Logbook.add("SYS", "eski oturumdan kalan mpv kapatıldı (pid $pid)")
                }
            }
            pidFile.delete()
        }
        val rx = Regex("""--input-ipc-server=.*fluxtube-mpv-(\d+)""")
        ProcessHandle.allProcesses().forEach { ph ->
            val args = ph.info().arguments().orElse(null) ?: return@forEach
            val owner = args.firstNotNullOfOrNull { rx.find(it)?.groupValues?.get(1)?.toLongOrNull() } ?: return@forEach
            if (owner != ProcessHandle.current().pid() && ProcessHandle.of(owner).map { it.isAlive }.orElse(false) == false) {
                ph.destroy()
                Logbook.add("SYS", "eski oturumdan kalan mpv kapatıldı (pid ${ph.pid()})")
            }
        }
    }

    /** mpv'yi aç ve IPC'ye bağlan; açılamazsa null (ör. bu sürümde olmayan bir ayar verildiyse). */
    private fun launch(exe: String, more: List<String>): Ipc? {
        if (!Desktop.windows) File(ipcPath).delete()
        proc = try {
            ProcessBuilder(
                listOf(
                    exe, "--idle=yes", "--no-video", "--no-terminal", "--ytdl=no", "--no-config",
                    "--prefetch-playlist=yes", // önceden eklenen şarkıyı çalan bitmeden aç
                    "--input-ipc-server=$ipcPath",
                    // Ses için büyük önbellek gereksiz (varsayılan 150 MB'a kadar büyüyordu).
                    "--demuxer-max-bytes=16MiB", "--demuxer-max-back-bytes=4MiB",
                    "--user-agent=${Net.UA}",
                    "--http-header-fields=Origin: https://www.youtube.com,Referer: https://www.youtube.com/",
                ) + more,
            ).redirectErrorStream(true).redirectOutput(ProcessBuilder.Redirect.DISCARD).start()
        } catch (e: IOException) {
            throw IOException("mpv açılamadı (kurulu mu?): ${e.message}")
        }
        val until = System.currentTimeMillis() + 10_000
        while (true) {
            if (!proc.isAlive) return null
            runCatching { if (Desktop.windows) PipeIpc(ipcPath) else if (File(ipcPath).exists()) SocketIpc(ipcPath) else null }
                .getOrNull()?.let { return it }
            if (System.currentTimeMillis() > until) { proc.destroy(); throw IOException("mpv yanıt vermiyor") }
            Thread.sleep(50)
        }
    }

    fun start() {
        killOrphans()
        val exe = Desktop.tool("mpv") ?: throw IOException(
            if (Desktop.windows) "mpv bulunamadı. Kur: winget install mpv-player.mpv-CI.MSVC" else "mpv bulunamadı (kurulu mu?)",
        )
        // FLUX_MPV_ARGS: ek mpv ayarları (ör. ses kartı olmayan test makinesinde --ao=null).
        val extra = System.getenv("FLUX_MPV_ARGS")?.split(' ')?.filter { it.isNotBlank() } ?: emptyList()
        // Windows'ta mpv kendini sistem medya denetimlerine yazmasın: onları pencere (arayüz) yönetiyor,
        // yoksa klavyedeki medya tuşları sırayı atlayıp doğrudan mpv'ye giderdi. Eski mpv'de bu ayar yok.
        val own = if (Desktop.windows) listOf("--media-controls=no") else emptyList()
        ipc = launch(exe, own + extra) ?: (if (own.isNotEmpty()) launch(exe, extra) else null)
            ?: throw IOException("mpv açılamadı ($exe)")
        runCatching {
            val started = proc.toHandle().info().startInstant().map { it.toEpochMilli().toString() }.orElse("")
            pidFile.writeText("${proc.pid()} $started")
        }
        Thread(::readLoop, "mpv-events").apply { isDaemon = true }.start()
        send("observe_property", 1, "pause")
        send("observe_property", 2, "time-pos")
        send("observe_property", 3, "duration")
        send("set_property", "volume", volume)
        post { restore(); buildSnapshot() }
        exec.scheduleWithFixedDelay({ post { buildSnapshot() } }, 250, 250, TimeUnit.MILLISECONDS)
        exec.scheduleWithFixedDelay({
            post { suggestions.nearEnd(isPlaying(), durMs, posMs); preload() }
        }, 1, 1, TimeUnit.SECONDS)
        exec.scheduleWithFixedDelay({ post { if (isPlaying()) save() } }, 10, 10, TimeUnit.SECONDS)
    }

    fun stop() {
        runCatching { exec.submit { save() }.get(2, TimeUnit.SECONDS) }
        runCatching { send("quit") }
        runCatching { proc.waitFor(2, TimeUnit.SECONDS) }
        if (::proc.isInitialized && proc.isAlive) proc.destroy()
        if (::ipc.isInitialized) runCatching { ipc.close() }
        if (!Desktop.windows) File(ipcPath).delete()
        pidFile.delete()
    }

    // --- mpv IPC ---

    @Synchronized
    private fun send(vararg cmd: Any) {
        val line = JSONObject().put("command", JSONArray(cmd.toList())).toString() + "\n"
        ipc.write(line.toByteArray())
    }

    private fun readLoop() {
        val r = ipc.input().bufferedReader(Charsets.UTF_8)
        while (true) {
            val line = runCatching { r.readLine() }.getOrNull() ?: break
            val o = runCatching { JSONObject(line) }.getOrNull() ?: continue
            when (o.optString("event")) {
                "property-change" -> when (o.optString("name")) {
                    "pause" -> paused = o.optBoolean("data", true)
                    "time-pos" -> if (!o.isNull("data")) posMs = (o.optDouble("data", 0.0) * 1000).toLong()
                    "duration" -> if (!o.isNull("data")) durMs = (o.optDouble("data", 0.0) * 1000).toLong()
                }
                "file-loaded" -> post { onLoaded() }
                "playback-restart" -> post { if (state == 2) state = 3 }
                "end-file" -> {
                    val reason = o.optString("reason")
                    val err = o.optString("file_error")
                    post { onEndFile(reason, err) }
                }
            }
        }
        Logbook.add("ERR", "mpv bağlantısı kapandı")
    }

    // --- çalma ---

    private fun isPlaying() = state == 3 && want && !paused

    /** i. şarkıyı yükle; adresi arka planda çözülür (indirilmişse dosya, değilse YouTube akışı). */
    private fun load(i: Int, startMs: Long = 0) {
        if (i !in items.indices) return
        posMs = startMs
        pendingSeekMs = startMs
        val id = items[i]
        durMs = (Library.get(id)?.durationSec ?: 0) * 1000
        enter(i)
        val tok = loadToken
        Thread {
            val url = runCatching { resolve(id) }
            post {
                if (tok != loadToken) return@post
                url.onSuccess { u ->
                    send("set_property", "pause", !want)
                    send("loadfile", u, "replace")
                }.onFailure { onError(it.message ?: "çözülemedi") }
            }
        }.start()
    }

    /** i. şarkı artık çalan şarkı. */
    private fun enter(i: Int) {
        index = i
        nextAdds = 0
        state = 2
        preId = null
        loadToken++
        Library.markPlayed(items[i])
        post { suggestions.onQueueChanged() }
        save()
    }

    /** Çalan bitince sıra kimde; kimsede değilse -1. */
    private fun nextIndex() = when {
        repeat == 1 -> index
        hasNext() -> index + 1
        repeat == 2 && items.isNotEmpty() -> 0
        else -> -1
    }

    /** Son 30 saniyede sıradakini çöz ve mpv'ye ekle. Olmazsa 8 sn'de bir denenir (sık istek YouTube'u engelletiyor). */
    private fun preload() {
        if (!isPlaying() || preBusy || preId != null || System.currentTimeMillis() < preAfter || durMs <= 0 || durMs - posMs > 30_000) return
        val id = items.getOrNull(nextIndex()) ?: return
        val tok = loadToken
        preBusy = true
        Thread {
            val url = runCatching { resolve(id) }
            post {
                preBusy = false
                if (tok != loadToken || items.getOrNull(nextIndex()) != id) return@post
                url.onSuccess { send("loadfile", it, "append-play"); preId = id }
                    .onFailure { preAfter = System.currentTimeMillis() + 8_000 }
            }
        }.start()
    }

    /** Sıra ya da tekrar değişti: önceden yüklenen artık sıradaki değilse mpv listesinden at. */
    private fun checkPreload() {
        if (preId != null && items.getOrNull(nextIndex()) != preId) { send("playlist-clear"); preId = null }
    }

    private fun resolve(id: String): String {
        val s = Library.get(id) ?: throw IOException("şarkı kitaplıkta yok")
        s.file?.let { f -> if (File(f).exists()) return f }
        if (!s.isRemote) throw IOException("dosya bulunamadı")
        if (!Net.online()) throw IOException("çevrimdışı ve indirilmemiş")
        if (!s.isSc) return Yt.audio(s.videoId).url
        // SoundCloud'da burada tam çalınamıyorsa (ülke engeli / DRM) aynı şarkı YouTube'dan; arayüz SC'de gibi görünür.
        return try {
            Sc.stream(s.scId).url
        } catch (e: Sc.Limited) {
            Yt.audio(ScYt.videoFor(s)).url
        }
    }

    private fun onLoaded() {
        if (pendingSeekMs > 0) { send("seek", pendingSeekMs / 1000.0, "absolute"); pendingSeekMs = 0 }
        state = 3
        errorsInRow = 0
        retried.clear()
    }

    private fun onEndFile(reason: String, err: String) {
        when (reason) {
            "eof" -> onEnded()
            "error" -> onError(err.ifBlank { "çalınamadı" })
            // "stop": yeni şarkı yüklenince öncekinin bitişi — yok say
        }
    }

    private fun onEnded() {
        val i = nextIndex()
        when {
            i < 0 -> { state = 4; buildSnapshot(); suggestions.onQueueChanged() }
            preId != null && preId == items[i] -> { posMs = 0; enter(i) } // mpv zaten geçti
            else -> load(i)
        }
    }

    private fun onError(msg: String) {
        val id = currentId() ?: return
        val s = Library.get(id)
        Logbook.add("ERR", "${s?.title ?: id}: $msg")
        if (!want) { state = 1; return }
        // Geçici ağ hatası ya da süresi dolmuş adres: atlamadan önce taze adresle iki kez dene (hemen, 3 sn sonra).
        val tries = retried.merge(id, 1, Int::plus) ?: 1
        if (s?.isRemote == true && !s.offline && Net.online() && tries <= 2) {
            if (s.isYt) Yt.forget(s.videoId)
            state = 2
            val tok = loadToken
            exec.schedule({ post { if (tok == loadToken) load(index, posMs) } }, (tries - 1) * 3L, TimeUnit.SECONDS)
            return
        }
        retried.remove(id)
        errorsInRow++
        if (errorsInRow < items.size && hasNext() && Prefs.skipOffline) load(index + 1)
        else { errorsInRow = 0; state = 1; want = false }
    }

    // --- kontroller (Bridge'den, player iş parçacığında) ---

    fun play() {
        if (items.isEmpty()) return
        want = true
        if (index < 0) index = 0
        if (state == 1 || state == 4) load(index, if (state == 1) posMs else 0) else send("set_property", "pause", false)
    }

    fun pause() { want = false; send("set_property", "pause", true) }

    fun toggle() { if (want && state != 4) pause() else play() }

    fun next() {
        when {
            hasNext() -> { want = true; load(index + 1) }
            repeat == 2 && items.isNotEmpty() -> { want = true; load(0) }
        }
    }

    fun prev() {
        if (posMs > 3000 || index <= 0) seek(0) else { load(index - 1) }
    }

    fun seek(ms: Long) {
        posMs = ms
        if (state == 3 || state == 2) send("seek", ms / 1000.0, "absolute") else pendingSeekMs = ms
    }

    fun jump(i: Int) { if (i in items.indices) { want = true; load(i) } }

    var volume = Prefs.get("volume").toIntOrNull() ?: 100
        private set

    fun setVolume(v: Int) {
        volume = v
        send("set_property", "volume", v)
    }

    fun cycleRepeat() {
        repeat = when (repeat) { 0 -> 2; 2 -> 1; else -> 0 }
        checkPreload()
        save(); suggestions.onQueueChanged()
    }

    /** mode: now | next | end | replace | shuffle | suggest (Android'deki doEnqueue ile aynı). */
    fun enqueue(ids: List<String>, mode: String, start: Int) {
        if (ids.isEmpty()) return
        val count = items.size
        val cur = index.coerceAtLeast(0)
        when (mode) {
            "replace", "shuffle" -> {
                items.clear(); items.addAll(if (mode == "shuffle") ids.shuffled() else ids)
                changed(); want = true
                load(if (mode == "shuffle") 0 else start.coerceIn(0, items.size - 1))
            }
            "now" -> if (count == 0) {
                items.addAll(ids); changed(); want = true; load(0)
            } else {
                items.addAll(cur + 1, ids); changed(); want = true; load(cur + 1)
            }
            "next" -> if (count == 0) {
                items.addAll(ids); index = 0; changed(); nextAdds = ids.size - 1
            } else {
                val at = (cur + 1 + nextAdds).coerceAtMost(count)
                items.addAll(at, ids); nextAdds += ids.size; changed()
            }
            else -> { // end, suggest
                items.addAll(ids); if (count == 0) index = 0; changed()
            }
        }
    }

    fun move(from: Int, to: Int) {
        if (from !in items.indices || to !in items.indices) return
        items.add(to, items.removeAt(from))
        index = when {
            from == index -> to
            from < index && to >= index -> index - 1
            from > index && to <= index -> index + 1
            else -> index
        }
        changed()
    }

    fun remove(i: Int) {
        if (i !in items.indices) return
        items.removeAt(i)
        when {
            i < index -> index--
            i == index -> if (items.isEmpty()) { clear(); return } else { changed(); load(i.coerceAtMost(items.size - 1)); return }
        }
        changed()
    }

    fun clearUpcoming() {
        if (index + 1 < items.size) { items.subList(index + 1, items.size).clear(); changed() }
    }

    fun clear() {
        loadToken++
        send("stop")
        preId = null
        items.clear(); index = -1; state = 1; want = false; posMs = 0; durMs = 0
        changed()
    }

    fun shuffleUpcoming() {
        val from = index + 1
        if (items.size - from < 2) return
        val rest = items.subList(from, items.size).shuffled()
        for (k in rest.indices) items[from + k] = rest[k]
        changed()
    }

    // --- durum, kayıt ---

    private fun changed() {
        qrev++
        queueIds = items.toList()
        checkPreload()
        save()
        // Android'deki gibi: sıra değişikliği öneri motoruna sonra bildirilir.
        post { suggestions.onQueueChanged() }
    }

    /** Arayüz için durum; player iş parçacığında çağır. */
    fun buildSnapshot(): JSONObject {
        val id = currentId()
        snapshot = JSONObject()
            .put("ready", true)
            .put("playing", isPlaying())
            .put("want", want)
            .put("state", state)
            .put("index", index)
            .put("count", items.size)
            .put("pos", posMs.coerceAtLeast(0))
            .put("dur", durMs)
            .put("repeat", repeat)
            .put("volume", volume)
            .put("cur", id?.let { Library.get(it)?.uiJson() } ?: JSONObject.NULL)
        return snapshot
    }

    private fun save() {
        val o = JSONObject()
            .put("ids", JSONArray(items))
            .put("index", index)
            .put("pos", posMs.coerceAtLeast(0))
            .put("repeat", repeat)
            .put("volume", volume)
        runCatching {
            val tmp = File(queueFile.parentFile, "queue.json.tmp")
            tmp.writeText(o.toString())
            com.flux.music.moveOver(tmp, queueFile)
        }
    }

    private fun restore() {
        val o = runCatching { JSONObject(queueFile.readText()) }.getOrNull() ?: return
        val ids = o.optJSONArray("ids") ?: return
        var idx = o.optInt("index", 0)
        for (i in 0 until ids.length()) {
            val id = ids.getString(i)
            if (Library.get(id) == null) { if (i < idx) idx--; continue }
            items.add(id)
        }
        if (items.isEmpty()) return
        index = idx.coerceIn(0, items.size - 1)
        posMs = o.optLong("pos", 0)
        repeat = o.optInt("repeat", 0)
        queueIds = items.toList()
        qrev++
        Logbook.add("SYS", "sıra geri yüklendi: ${items.size} şarkı")
    }
}

/** mpv JSON IPC bağlantısı: Linux'ta Unix soketi, Windows'ta adlandırılmış kanal. */
private interface Ipc {
    fun write(bytes: ByteArray)
    fun input(): java.io.InputStream
    fun close()
}

private class SocketIpc(path: String) : Ipc {
    private val ch = SocketChannel.open(StandardProtocolFamily.UNIX).apply { connect(UnixDomainSocketAddress.of(path)) }
    override fun write(bytes: ByteArray) {
        val buf = ByteBuffer.wrap(bytes)
        while (buf.hasRemaining()) ch.write(buf)
    }
    override fun input(): java.io.InputStream = Channels.newInputStream(ch)
    override fun close() = ch.close()
}

/**
 * Windows adlandırılmış kanalı. Düz dosya gibi açılırsa okuma beklerken yazma da kilitlenir
 * (şarkı duraklatılmışken mpv hiçbir şey göndermez, komutlar takılır); bu yüzden kanal
 * eşzamansız (overlapped) açılır: okuma ve yazma birbirini beklemez.
 */
private class PipeIpc(path: String) : Ipc {
    private val ch = AsynchronousFileChannel.open(java.nio.file.Paths.get(path), StandardOpenOption.READ, StandardOpenOption.WRITE)
    override fun write(bytes: ByteArray) {
        val buf = ByteBuffer.wrap(bytes)
        while (buf.hasRemaining()) ch.write(buf, 0).get()
    }
    override fun input(): java.io.InputStream = object : java.io.InputStream() {
        private val one = ByteArray(1)
        override fun read(): Int = if (read(one, 0, 1) < 0) -1 else one[0].toInt() and 0xff
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (len == 0) return 0
            return try {
                ch.read(ByteBuffer.wrap(b, off, len), 0).get().let { if (it <= 0) -1 else it }
            } catch (e: Exception) {
                -1 // kanal kapandı (mpv çıktı)
            }
        }
    }
    override fun close() = ch.close()
}
