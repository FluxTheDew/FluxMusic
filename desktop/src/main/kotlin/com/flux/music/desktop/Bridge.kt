package com.flux.music.desktop

import com.flux.music.Downloads
import com.flux.music.Library
import com.flux.music.Logbook
import com.flux.music.Net
import com.flux.music.Prefs
import com.flux.music.Song
import com.flux.music.Yt
import com.flux.music.YtAccount
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit

/**
 * Android'deki MainActivity.Bridge'in masaüstü karşılığı: arayüz (app.js) aynı
 * fonksiyonları aynı adlarla çağırır, fm-shim.js bunları buraya iletir.
 * Dönüş: (tür, metin) — tür "s" metin, "n" sayı, "b" mantıksal, "v" yok.
 */
class Bridge(private val player: MpvPlayer, private val version: String) {

    /** Uzun işler (ağ): arayüz FMcb(req, sonuç) bekler. */
    val asyncMethods = setOf(
        "search", "importLink", "openList", "openYt", "home", "similar", "artist",
        "syncAccount", "syncList", "scanLocal",
    )

    /** Oynatıcı iş parçacığında çalıştır ve sonucu bekle. */
    private fun <T> onPlayer(block: () -> T): T {
        val f = java.util.concurrent.CompletableFuture<T>()
        player.post { runCatching(block).fold({ f.complete(it) }, { f.completeExceptionally(it) }) }
        return f.get(5, TimeUnit.SECONDS)
    }

    private fun notYet(what: String) = Logbook.add("SYS", "masaüstünde henüz yok: $what")

    fun call(name: String, a: JSONArray): Pair<String, String> {
        fun s(i: Int) = a.optString(i)
        fun n(i: Int) = a.optDouble(i, 0.0).toInt()
        fun str(v: String) = "s" to v
        fun num(v: Int) = "n" to v.toString()
        val void = "v" to ""

        if (name in asyncMethods) return str(async {
            when (name) {
                "search" -> Yt.search(s(1), s(2))
                "importLink" -> Yt.importLink(s(1))
                "openList" -> Yt.playlist(s(1))
                "openYt" -> try {
                    YtAccount.openList(s(1))
                } catch (e: Exception) {
                    Logbook.add("SYS", "liste API'den açılamadı (${e.message}), NewPipe deneniyor")
                    Yt.playlist("https://www.youtube.com/playlist?list=${s(1)}")
                }
                "home" -> YtAccount.home()
                "similar" -> YtAccount.similar(s(1))
                "artist" -> YtAccount.artist(s(1))
                "syncAccount" -> YtAccount.syncAll()
                "syncList" -> {
                    val p = Library.playlist(s(1)) ?: throw IOException("liste yok")
                    val src = p.src?.removePrefix("yt:") ?: throw IOException("bu liste YouTube'dan gelmemiş")
                    JSONObject().put("songs", YtAccount.syncOne(src, null))
                }
                "scanLocal" -> JSONObject().put("count", Library.replaceLocal(LocalMusic.scan()))
                else -> throw IOException("bilinmeyen: $name")
            }
        })

        return when (name) {
            "version" -> str(version)
            "state" -> str(state())
            "queue" -> str(JSONArray().apply {
                for (id in player.queueIds) put(Library.get(id)?.uiJson() ?: JSONObject().put("id", id).put("title", id).put("artist", ""))
            }.toString())

            // çalma
            "play" -> { onPlayer { player.play() }; void }
            "pause" -> { onPlayer { player.pause() }; void }
            "toggle" -> { onPlayer { player.toggle() }; void }
            "next" -> {
                onPlayer {
                    if (!player.hasNext() && player.suggestions.canSkip()) player.suggestions.skip() else player.next()
                }; void
            }
            "prev" -> { onPlayer { player.prev() }; void }
            "seek" -> { onPlayer { player.seek(a.optDouble(0, 0.0).toLong()) }; void }
            "jump" -> { onPlayer { player.jump(n(0)) }; void }
            "repeat" -> { onPlayer { player.cycleRepeat() }; void }

            // sıra
            "enqueue" -> {
                val ids = parseSongs(s(0)).map { it.id }
                val mode = s(1)
                if (mode != "replace" && mode != "shuffle" && mode != "suggest") autoDownload(ids)
                onPlayer { player.enqueue(ids, mode, n(2)) }
                num(ids.size)
            }
            "move" -> { onPlayer { player.move(n(0), n(1)) }; void }
            "remove" -> { onPlayer { player.remove(n(0)) }; void }
            "clearUpcoming" -> { onPlayer { player.clearUpcoming() }; void }
            "clearQueue" -> { onPlayer { player.clear() }; void }
            "shuffleUpcoming" -> { onPlayer { player.shuffleUpcoming() }; void }
            "saveQueue" -> str(Library.createPlaylist(s(0), player.queueIds))

            // kitaplık
            "library" -> str(songsJson(Library.all().sortedByDescending { it.addedAt }))
            "remember" -> num(parseSongs(s(0)).size)
            "like" -> { Library.setLiked(s(0), a.optBoolean(1)); void }
            "deleteDownload" -> { Library.deleteDownload(s(0)); void }
            "forget" -> { Library.forget(s(0)); void }
            "stats" -> str(Library.all().let { all ->
                JSONObject().put("songs", all.size)
                    .put("downloaded", all.count { it.isYt && it.offline })
                    .put("local", all.count { it.isLocal })
                    .put("bytes", Library.usedBytes()).toString()
            })

            // listeler
            "playlists" -> str(JSONArray().apply {
                for (p in Library.playlists()) {
                    val songs = p.songs.mapNotNull { Library.get(it) }
                    put(JSONObject().put("id", p.id).put("name", p.name).put("count", songs.size)
                        .put("yt", p.src != null).put("dl", songs.count { it.offline })
                        .put("cover", "pl:" + p.id).put("coverV", Library.coverVersion(p))
                        .put("custom", Library.coverFile(p.id).exists())
                        .put("src", p.src ?: JSONObject.NULL).put("ids", JSONArray(p.songs)))
                }
            }.toString())
            "playlist" -> str(Library.playlist(s(0))?.let { p ->
                JSONObject().put("id", p.id).put("name", p.name).put("yt", p.src != null)
                    .put("cover", "pl:" + p.id).put("coverV", Library.coverVersion(p))
                    .put("custom", Library.coverFile(p.id).exists())
                    .put("songs", JSONArray(songsJson(p.songs.mapNotNull { Library.get(it) }))).toString()
            } ?: "null")
            "createPlaylist" -> {
                val ids = parseSongs(s(1)).map { it.id }
                autoDownload(ids)
                str(Library.createPlaylist(s(0), ids))
            }
            "addToPlaylist" -> {
                val ids = parseSongs(s(1)).map { it.id }
                autoDownload(ids)
                Library.editPlaylist(s(0)) { p -> p.copy(songs = (p.songs + ids).toMutableList()) }
                num(ids.size)
            }
            "plRemove" -> { Library.editPlaylist(s(0)) { p -> if (n(1) in p.songs.indices) p.songs.removeAt(n(1)); p }; void }
            "plMove" -> {
                Library.editPlaylist(s(0)) { p ->
                    if (n(1) in p.songs.indices && n(2) in p.songs.indices) p.songs.add(n(2), p.songs.removeAt(n(1))); p
                }; void
            }
            "plRename" -> { Library.editPlaylist(s(0)) { p -> p.copy(name = s(1)) }; void }
            "plDelete" -> { Library.editPlaylist(s(0)) { null }; void }
            "removeCover" -> { Library.coverFile(s(0)).delete(); Library.bump(); void }
            "pickCover" -> { notYet("galeriden kapak seçme"); void }

            // indirme
            "download" -> num(Downloads.enqueue(parseSongs(s(0)).map { it.id }))
            "downloads" -> str(Downloads.json().toString())
            "dlCancel" -> { Downloads.cancelAll(); void }
            "dlClear" -> { Downloads.clearFinished(); void }

            // öneriler
            "suggestions" -> str(player.suggestions.json)
            "suggestChips" -> str(player.suggestions.chipsJson)
            "refreshSuggestions" -> { player.post { player.suggestions.refresh() }; void }
            "setSuggestChip" -> { val i = n(0); player.post { player.suggestions.setChip(i) }; void }

            // hesap
            "account" -> str(YtAccount.json().toString())
            "login" -> { notYet("YouTube girişi"); void }
            "logout" -> { YtAccount.logout(); void }

            // ayarlar
            "prefs" -> str(Prefs.json().toString())
            "setPref" -> { Prefs.set(s(0), s(1)); void }

            // güncelleme (masaüstünde şimdilik yok)
            "checkUpdate", "installUpdate" -> { notYet("uygulama içi güncelleme"); void }

            // teşhis, olaylar
            "boot" -> { Logbook.add("SYS", "arayüz: ${s(0)}"); void }
            "touch" -> void
            "jsError" -> { Logbook.add("JS", s(0).take(400)); void }
            "logs" -> str(JSONArray().apply {
                for (l in Logbook.since(a.optDouble(0, 0.0).toLong())) {
                    put(JSONObject().put("id", l.id).put("t", l.time).put("tag", l.tag).put("msg", l.text))
                }
            }.toString())
            "clearLogs" -> { Logbook.clear(); void }

            else -> throw NoSuchMethodException(name)
        }
    }

    private fun state(): String {
        // Her istekte taze (Android'de olaylarla güncelleniyor; burada sorulunca hazırla).
        val o = JSONObject(onPlayer { player.buildSnapshot() }.toString())
        return o.put("qrev", player.qrev)
            .put("lrev", Library.rev)
            .put("drev", Downloads.rev)
            .put("dlActive", Downloads.active())
            .put("online", Net.online())
            .put("arev", YtAccount.rev)
            .put("srev", player.suggestions.rev)
            .put("syncing", YtAccount.syncing)
            .put("update", JSONObject().put("phase", "idle").put("current", version).put("latest", "")
                .put("notes", "").put("progress", 0).put("error", JSONObject.NULL))
            .toString()
    }

    private fun async(work: () -> Any): String = try {
        JSONObject().put("ok", true).put("data", work()).toString()
    } catch (e: Throwable) {
        Logbook.add("ERR", e.message ?: e.javaClass.simpleName)
        JSONObject().put("ok", false).put("error", e.message ?: e.javaClass.simpleName).toString()
    }

    private fun songsJson(list: List<Song>) = JSONArray().apply { list.forEach { put(it.uiJson()) } }.toString()

    /** Arayüzden gelen şarkılar → kitaplığa kaydedilmiş Song'lar (Android ile aynı). */
    private fun parseSongs(json: String): List<Song> {
        val a = JSONArray(json)
        val list = (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            val id = o.getString("id")
            Library.get(id) ?: Song(
                id = id,
                title = o.optString("title", "?"),
                artist = o.optString("artist", ""),
                durationSec = o.optLong("dur", 0),
                thumb = o.optString("thumb", ""),
            )
        }
        return Library.upsertAll(list)
    }

    private fun autoDownload(ids: List<String>) {
        val mode = Prefs.get("autoDl")
        if (mode == "always" || (mode == "wifi" && Net.unmetered())) Downloads.enqueue(ids)
    }
}

/** Telefondaki "yerel müzik" karşılığı: ~/Music altındaki ses dosyaları. */
object LocalMusic {
    private val ext = setOf("mp3", "flac", "m4a", "ogg", "opus", "wav", "aac")

    fun scan(root: File = File(System.getProperty("user.home"), "Music")): List<Song> =
        root.walkTopDown().filter { it.isFile && it.extension.lowercase() in ext }.map { f ->
            val base = f.nameWithoutExtension
            val (artist, title) = base.split(" - ", limit = 2).let { if (it.size == 2) it[0] to it[1] else "" to base }
            Song(id = "local:" + f.absolutePath, title = title.trim(), artist = artist.trim(), durationSec = 0,
                thumb = "", file = f.absolutePath, addedAt = f.lastModified())
        }.toList()
}
