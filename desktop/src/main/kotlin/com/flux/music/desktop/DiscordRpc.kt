package com.flux.music.desktop

import com.flux.music.Logbook
import com.flux.music.Prefs
import com.flux.music.Sc
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.StandardProtocolFamily
import java.net.UnixDomainSocketAddress
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.channels.SocketChannel
import java.util.UUID

/**
 * Discord'da "dinliyor" durumu (Rich Presence). Discord istemcisinin yerel IPC soketine bağlanır
 * (resmi istemci, Flatpak, Snap, Vesktop). Çalan şarkıyı [MpvPlayer.snapshot]'tan okur; ne
 * gösterileceği ayarlardan seçilir (discord* anahtarları, bkz. Prefs).
 */
class DiscordRpc(private val player: MpvPlayer) {
    private var ch: SocketChannel? = null
    private var lastKey = ""
    private var lastSent = 0L
    private var lastPlaying = 0L
    private var nextTry = 0L
    private var connectedOnce = false
    private val links = HashMap<String, String>()

    fun start() {
        Thread({
            while (true) {
                try { tick() } catch (e: Exception) { close() }
                Thread.sleep(2000)
            }
        }, "discord-rpc").apply { isDaemon = true; start() }
    }

    private fun appId() = Prefs.get("discordAppId").trim().ifEmpty { APP_ID }

    private fun tick() {
        val want = Prefs.get("discord") == "true" && appId().isNotEmpty()
        status = when { Prefs.get("discord") != "true" -> "KAPALI"; appId().isEmpty() -> "KİMLİK YOK"; ch != null -> "BAĞLI"; else -> "DISCORD YOK" }
        if (!want) { if (ch != null) { clear(); close() }; return }
        // Şarkı arası: kullanıcı durdurmadıysa sıradaki yüklenene kadar eski durum kalsın (en çok 20 sn).
        val s = player.snapshot
        if (s.optBoolean("playing")) lastPlaying = System.currentTimeMillis()
        else if (s.optBoolean("want") && System.currentTimeMillis() - lastPlaying < 20_000) return
        val act = activity()
        // Konum 3 sn'den fazla kaydıysa (ileri sarma) da yenile; Discord sınırı: 20 sn'de 5 güncelleme.
        val key = act?.let { it.toString().replace(Regex("\"timestamps\":\\{[^}]*\\}"), "") + "|" + (it.optJSONObject("timestamps")?.optLong("start")?.div(3000) ?: 0) } ?: "none"
        if (key == lastKey && System.currentTimeMillis() - lastSent < 15 * 60_000) return
        if (ch == null) {
            if (System.currentTimeMillis() < nextTry) return
            if (!connect()) { nextTry = System.currentTimeMillis() + 15_000; return }
        }
        send(1, JSONObject().put("cmd", "SET_ACTIVITY").put("nonce", UUID.randomUUID().toString())
            .put("args", JSONObject().put("pid", ProcessHandle.current().pid()).put("activity", act ?: JSONObject.NULL)))
        read()
        lastKey = key
        lastSent = System.currentTimeMillis()
    }

    /** Gösterilecek etkinlik; göstermeyecekse null (durum temizlenir). */
    private fun activity(): JSONObject? {
        val s = player.snapshot
        val cur = s.optJSONObject("cur") ?: return null
        val playing = s.optBoolean("playing")
        if (!playing && Prefs.get("discordPaused") != "true") return null
        val title = cur.optString("title").trim()
        val artist = cur.optString("artist").trim()
        val showTitle = Prefs.get("discordTitle") == "true"
        val showArtist = Prefs.get("discordArtist") == "true"
        val details = when {
            showTitle && title.isNotEmpty() -> title
            showArtist && artist.isNotEmpty() -> artist
            else -> "Müzik dinliyor"
        }
        val state = when {
            showTitle && showArtist && artist.isNotEmpty() -> artist
            !playing -> "Duraklatıldı"
            else -> null
        }
        val a = JSONObject().put("type", 2).put("details", fit(details))
        state?.let { a.put("state", fit(it)) }
        // Üye listesinde "… dinliyor": uygulama adı, şarkı adı ya da sanatçı.
        // 0: uygulama adı, 1: state satırı, 2: details satırı.
        a.put("status_display_type", when (Prefs.get("discordStatus")) {
            "title" -> if (showTitle && details == title) 2 else 0
            "artist" -> when { !showArtist || artist.isEmpty() -> 0; state == artist -> 1; details == artist -> 2; else -> 0 }
            else -> 0
        })
        if (playing) {
            val pos = s.optLong("pos"); val dur = s.optLong("dur").takeIf { it > 0 } ?: cur.optLong("dur") * 1000
            val start = System.currentTimeMillis() - pos
            val ts = JSONObject().put("start", start)
            if (dur > pos) ts.put("end", start + dur)
            a.put("timestamps", ts)
        }
        val assets = JSONObject()
        val thumb = cur.optString("thumb")
        if (Prefs.get("discordCover") == "true" && thumb.startsWith("https://")) {
            assets.put("large_image", thumb)
            if (showTitle && title.isNotEmpty()) assets.put("large_text", fit(title))
            assets.put("small_image", ICON).put("small_text", if (playing) "Flux Music" else "Duraklatıldı")
        } else {
            assets.put("large_image", ICON).put("large_text", "Flux Music")
        }
        a.put("assets", assets)
        if (Prefs.get("discordButton") == "true" && showTitle) link(cur.optString("id"))?.let { (label, url) ->
            a.put("buttons", JSONArray().put(JSONObject().put("label", label).put("url", url)))
        }
        return a
    }

    private fun link(id: String): Pair<String, String>? = when {
        id.startsWith("yt:") -> "YouTube Music'te dinle" to "https://music.youtube.com/watch?v=" + id.removePrefix("yt:")
        id.startsWith("sc:") -> links.getOrPut(id) {
            runCatching { Sc.track(id.removePrefix("sc:")).optString("url") }.getOrNull().orEmpty()
        }.takeIf { it.startsWith("https://") }?.let { "SoundCloud'da dinle" to it }
        else -> null
    }

    private fun fit(t: String) = (if (t.length < 2) "$t  " else t).take(128)

    private fun clear() = runCatching {
        send(1, JSONObject().put("cmd", "SET_ACTIVITY").put("nonce", UUID.randomUUID().toString())
            .put("args", JSONObject().put("pid", ProcessHandle.current().pid())))
        read()
    }

    // --- IPC: [op:int32 LE][len:int32 LE][JSON] ---

    private fun connect(): Boolean {
        for (path in sockets()) {
            val c = try {
                SocketChannel.open(StandardProtocolFamily.UNIX).apply { connect(UnixDomainSocketAddress.of(path.path)) }
            } catch (e: IOException) { continue }
            ch = c
            try {
                send(0, JSONObject().put("v", 1).put("client_id", appId()))
                val (op, msg) = read()
                if (op == 1 && msg.optString("evt") == "READY") {
                    if (!connectedOnce) Logbook.add("SYS", "Discord'a bağlanıldı")
                    connectedOnce = true
                    status = "BAĞLI"
                    lastKey = ""
                    return true
                }
                Logbook.add("ERR", "Discord: " + msg.optJSONObject("data")?.optString("message").orEmpty().ifEmpty { msg.toString().take(120) })
            } catch (e: IOException) { }
            close()
        }
        return false
    }

    private fun sockets(): List<File> {
        val dirs = listOfNotNull(System.getenv("XDG_RUNTIME_DIR"), System.getenv("TMPDIR"), "/tmp").distinct()
        val subs = listOf("", "app/com.discordapp.Discord/", "app/com.discordapp.DiscordCanary/", "snap.discord/",
            ".flatpak/dev.vencord.Vesktop/xdg-run/", "app/dev.vencord.Vesktop/")
        return dirs.flatMap { d -> subs.flatMap { s -> (0..9).map { File("$d/${s}discord-ipc-$it") } } }.filter { it.exists() }
    }

    private fun send(op: Int, o: JSONObject) {
        val c = ch ?: throw IOException("bağlı değil")
        val body = o.toString().toByteArray()
        val b = ByteBuffer.allocate(8 + body.size).order(ByteOrder.LITTLE_ENDIAN).putInt(op).putInt(body.size).put(body)
        b.flip()
        while (b.hasRemaining()) c.write(b)
    }

    private fun read(): Pair<Int, JSONObject> {
        val c = ch ?: throw IOException("bağlı değil")
        val h = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN)
        while (h.hasRemaining()) if (c.read(h) < 0) throw IOException("Discord bağlantısı kapandı")
        h.flip()
        val op = h.int; val len = h.int
        if (len < 0 || len > 1 shl 20) throw IOException("Discord: bozuk yanıt")
        val body = ByteBuffer.allocate(len)
        while (body.hasRemaining()) if (c.read(body) < 0) throw IOException("Discord bağlantısı kapandı")
        if (op == 2) throw IOException("Discord bağlantıyı kapattı")
        return op to runCatching { JSONObject(String(body.array())) }.getOrElse { JSONObject() }
    }

    private fun close() {
        runCatching { ch?.close() }
        ch = null
        lastKey = ""
    }

    companion object {
        /** Ayarlardaki rozet için: KAPALI | KİMLİK YOK | DISCORD YOK | BAĞLI */
        @Volatile var status = "—"
        /** Discord geliştirici portalındaki "Flux Music" uygulaması. */
        const val APP_ID = "1580670742280798345"
        const val ICON = "https://raw.githubusercontent.com/FluxTheDew/FluxMusic/main/desktop/dist/icons/256.png"
    }
}
