package com.flux.music.desktop

import com.flux.music.Downloads
import com.flux.music.Library
import com.flux.music.Logbook
import com.flux.music.Net
import com.flux.music.Platform
import com.flux.music.Prefs
import com.flux.music.Remote
import com.flux.music.Sc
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
        "search", "searchAll", "importLink", "openList", "openYt", "home", "similar", "artist",
        "syncAccount", "syncList", "scanLocal",
        "login", "scLogin", "scSync", "pickDlDir", "pickLocalDir",
        "scTrack", "scListCard", "scMore", "scLibrary", "scFollow", "scComments", "scWave", "scLike", "scComment", "scFeed",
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
                "search" -> if (s(3) == "sc") Sc.searchJson(s(1), s(2)) else Yt.search(s(1), s(2))
                "searchAll" -> if (s(2) == "sc") Sc.searchAll(s(1)) else YtAccount.searchAll(s(1))
                "importLink" -> Yt.importLink(s(1))
                "openList" -> if (s(1).startsWith("sc:")) Sc.openList(s(1).removePrefix("sc:")) else Yt.playlist(s(1))
                "openYt" -> if (s(1).startsWith("sc:")) Sc.openList(s(1).removePrefix("sc:")) else try {
                    YtAccount.openList(s(1))
                } catch (e: Exception) {
                    Logbook.add("SYS", "liste API'den açılamadı (${e.message}), NewPipe deneniyor")
                    Yt.playlist("https://www.youtube.com/playlist?list=${s(1)}")
                }
                "home" -> if (s(1) == "sc") Sc.home() else YtAccount.home(s(2).ifEmpty { null })
                "similar" -> YtAccount.similar(s(1))
                "artist" -> if (s(1).startsWith("sc:")) Sc.artist(s(1).removePrefix("sc:")) else YtAccount.artist(s(1))
                "scTrack" -> Sc.track(s(1).removePrefix("sc:"))
                "scFeed" -> Sc.feed(60)
                "scLibrary" -> Sc.library()
                "scMore" -> Sc.more(s(1))
                "scListCard" -> Sc.listCard(s(1).removePrefix("sc:"))
                "scFollow" -> { Sc.follow(s(1).removePrefix("sc:"), s(2) == "true"); JSONObject().put("ok", true) }
                "scComments" -> Sc.comments(s(1).removePrefix("sc:"))
                "scWave" -> Sc.waveform(s(1))
                "scLike" -> { Sc.like(s(1).removePrefix("sc:"), a.optBoolean(2)); JSONObject().put("liked", a.optBoolean(2)) }
                "scComment" -> Sc.comment(s(1).removePrefix("sc:"), s(2), a.optLong(3))
                "syncAccount" -> YtAccount.syncAll()
                "syncList" -> {
                    val p = Library.playlist(s(1)) ?: throw IOException("liste yok")
                    val src = p.src ?: throw IOException("bu liste bir hesaptan gelmemiş")
                    JSONObject().put("songs",
                        if (src.startsWith("sc:")) Sc.syncOne(src.removePrefix("sc:"), null)
                        else YtAccount.syncOne(src.removePrefix("yt:"), null))
                }
                "scanLocal" -> JSONObject().put("count", Library.replaceLocal(LocalMusic.scan()))
                "login" -> JSONObject().put("ok", loginYt())
                "scLogin" -> JSONObject().put("ok", loginSc())
                "scSync" -> Sc.syncAll()
                "pickDlDir" -> {
                    val d = Desktop.pickFolder("İndirme klasörü", Library.musicDir.absolutePath)
                    if (d != null) Library.setMusicDir(File(d))
                    JSONObject().put("path", d ?: JSONObject.NULL)
                }
                "pickLocalDir" -> {
                    val d = Desktop.pickFolder("Yerel müzik klasörü", LocalMusic.root().absolutePath)
                    if (d == null) JSONObject().put("path", JSONObject.NULL)
                    else {
                        Prefs.set("localDir", d)
                        JSONObject().put("path", d).put("count", Library.replaceLocal(LocalMusic.scan()))
                    }
                }
                else -> throw IOException("bilinmeyen: $name")
            }
        })

        return when (name) {
            "version" -> str(version)
            "state" -> str(state())
            "discordStatus" -> str(DiscordRpc.status)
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
            "setVolume" -> { val v = n(0).coerceIn(0, 130); onPlayer { player.setVolume(v) }; Prefs.set("volume", v.toString()); void }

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
            "saveQueue" -> str(Library.createPlaylist(s(0), player.queueIds).also { Remote.created(it, Prefs.get("mode")) })

            // kitaplık
            "library" -> str(songsJson(Library.all().sortedByDescending { it.addedAt }))
            "remember" -> num(parseSongs(s(0)).size)
            "like" -> { Library.setLiked(s(0), a.optBoolean(1)); Remote.like(s(0), a.optBoolean(1)); void }
            "deleteDownload" -> { Library.deleteDownload(s(0)); void }
            "forget" -> { Library.forget(s(0)); void }
            "stats" -> str(Library.all().let { all ->
                JSONObject().put("songs", all.size)
                    .put("downloaded", all.count { it.isRemote && it.offline })
                    .put("local", all.count { it.isLocal })
                    .put("bytes", Library.usedBytes()).toString()
            })

            // listeler
            "playlists" -> str(JSONArray().apply {
                for (p in Library.playlists()) {
                    val songs = p.songs.mapNotNull { Library.get(it) }
                    put(JSONObject().put("id", p.id).put("name", p.name).put("count", songs.size)
                        .put("yt", p.src != null).put("sc", p.src?.startsWith("sc:") == true).put("dl", songs.count { it.offline })
                        .put("cover", "pl:" + p.id).put("coverV", Library.coverVersion(p))
                        .put("custom", Library.coverFile(p.id).exists())
                        .put("src", p.src ?: JSONObject.NULL).put("ids", JSONArray(p.songs)))
                }
            }.toString())
            "playlist" -> str(Library.playlist(s(0))?.let { p ->
                JSONObject().put("id", p.id).put("name", p.name).put("yt", p.src != null).put("sc", p.src?.startsWith("sc:") == true)
                    .put("cover", "pl:" + p.id).put("coverV", Library.coverVersion(p))
                    .put("custom", Library.coverFile(p.id).exists())
                    .put("songs", JSONArray(songsJson(p.songs.mapNotNull { Library.get(it) }))).toString()
            } ?: "null")
            "createPlaylist" -> {
                val ids = parseSongs(s(1)).map { it.id }
                autoDownload(ids)
                val pid = Library.createPlaylist(s(0), ids)
                Remote.created(pid, Prefs.get("mode"))
                str(pid)
            }
            "addToPlaylist" -> {
                val ids = parseSongs(s(1)).map { it.id }
                autoDownload(ids)
                Library.editPlaylist(s(0)) { p -> p.copy(songs = (p.songs + ids).toMutableList()) }
                Remote.added(s(0), ids)
                num(ids.size)
            }
            "plRemove" -> {
                var gone: String? = null
                Library.editPlaylist(s(0)) { p -> if (n(1) in p.songs.indices) gone = p.songs.removeAt(n(1)); p }
                gone?.let { Remote.removed(s(0), it) }; void
            }
            "plMove" -> {
                Library.editPlaylist(s(0)) { p ->
                    if (n(1) in p.songs.indices && n(2) in p.songs.indices) p.songs.add(n(2), p.songs.removeAt(n(1))); p
                }; Remote.moved(s(0)); void
            }
            "plRename" -> { Library.editPlaylist(s(0)) { p -> p.copy(name = s(1)) }; Remote.renamed(s(0), s(1)); void }
            "plDelete" -> { Remote.deleting(s(0)); Library.editPlaylist(s(0)) { null }; void }
            "removeCover" -> { Library.coverFile(s(0)).delete(); Library.bump(); void }
            "pickCover" -> {
                val pid = s(0)
                Thread {
                    runCatching {
                        val f = Desktop.pickImage("Liste kapağı") ?: return@runCatching
                        // Kapaklar her yerde JPEG diye sunuluyor; PNG/WebP ise ImageIO ile çevir.
                        val img = javax.imageio.ImageIO.read(f)
                        if (img != null) {
                            val rgb = java.awt.image.BufferedImage(img.width, img.height, java.awt.image.BufferedImage.TYPE_INT_RGB)
                            rgb.createGraphics().apply { drawImage(img, 0, 0, java.awt.Color.BLACK, null); dispose() }
                            javax.imageio.ImageIO.write(rgb, "jpg", Library.coverFile(pid))
                        } else f.copyTo(Library.coverFile(pid), overwrite = true)
                        Library.bump()
                    }.onFailure { Logbook.add("ERR", "kapak seçilemedi: ${it.message}") }
                }.start()
                void
            }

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
            "logout" -> { YtAccount.logout(); BrowserLogin.forget("youtube"); void }
            "scAccount" -> str(Sc.json().toString())
            "loginCancel" -> { BrowserLogin.cancel(); void }
            "scLogout" -> { Sc.logout(); BrowserLogin.forget("soundcloud"); void }
            "dirs" -> str(JSONObject()
                .put("dl", Library.musicDir.absolutePath)
                .put("local", LocalMusic.root().absolutePath)
                .put("browser", BrowserLogin.describe())
                .toString())

            // ayarlar
            "prefs" -> str(Prefs.json().toString())
            "setPref" -> { Prefs.set(s(0), s(1)); void }

            // güncelleme (masaüstünde şimdilik yok)
            "checkUpdate" -> { Updater.check(); void }
            "installUpdate" -> { Updater.install(); void }
            "restartApp" -> { Updater.restart(); void }
            // Pencere kapanırken: sıra kaydedilsin, mpv kapansın (Windows'ta süreç nazikçe durdurulamıyor).
            "quit" -> { kotlin.concurrent.thread { Thread.sleep(150); System.exit(0) }; void }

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
            .put("pyrev", Library.playRev)
            .put("drev", Downloads.rev)
            .put("dlActive", Downloads.active())
            .put("online", Net.online())
            .put("arev", YtAccount.rev)
            .put("screv", Sc.rev)
            .put("scSyncing", Sc.syncing)
            .put("srev", player.suggestions.rev)
            .put("syncing", YtAccount.syncing)
            .put("update", Updater.json())
            .toString()
    }

    /** YouTube: Google girişi → youtube.com'a dönünce SAPISID çerezi gelir. */
    private val ytHosts = listOf("youtube.com", "music.youtube.com")

    /** Çerezlerden YouTube oturum çerezi (SAPISID yoksa null). */
    private fun ytCookie(cookies: List<BrowserLogin.Cookie>): String? {
        val yt = cookies.filter { it.domain.trimStart('.').let { d -> d == "youtube.com" || d == "music.youtube.com" } }
        return if (yt.none { (it.name == "SAPISID" || it.name == "__Secure-3PAPISID") && it.value.isNotEmpty() }) null
        else yt.sortedBy { it.domain.length }.associateBy { it.name }.values.joinToString("; ") { "${it.name}=${it.value}" }
    }

    init {
        Updater.current = version
        Platform.freshYtCookie = { BrowserLogin.peek("youtube", "https://music.youtube.com/", ytHosts, ::ytCookie) }
    }

    private fun loginYt(): Boolean {
        val url = "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&passive=true" +
            "&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F"
        val cookie = BrowserLogin.run("youtube", url, ytHosts, ::ytCookie) ?: return false
        YtAccount.save(cookie)
        runCatching { YtAccount.fetchInfo() }.onFailure { Logbook.add("ERR", "YouTube profili alınamadı: ${it.message}") }
        return true
    }

    /** SoundCloud: girişten sonra oauth_token çerezi. */
    private fun loginSc(): Boolean {
        val token = BrowserLogin.run("soundcloud", "https://soundcloud.com/signin", listOf("soundcloud.com")) { cookies ->
            cookies.firstOrNull { it.name == "oauth_token" && it.domain.endsWith("soundcloud.com") && it.value.isNotEmpty() }?.value
        } ?: return false
        Sc.save(token)
        return true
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

/** Telefondaki "yerel müzik" karşılığı: seçilen klasördeki (yoksa ~/Music) ses dosyaları. */
object LocalMusic {
    private val ext = setOf("mp3", "flac", "m4a", "ogg", "opus", "wav", "aac", "webm")

    fun root(): File = Prefs.get("localDir").ifBlank { null }?.let { File(it) }?.takeIf { it.isDirectory }
        ?: File(System.getProperty("user.home"), "Music")

    fun scan(root: File = root()): List<Song> {
        // Uygulamanın indirdiği dosyalar zaten kitaplıkta: yerel diye ikinci kez eklenmesin.
        val downloaded = Library.all().filter { it.isRemote }.mapNotNull { it.file }.toSet()
        return root.walkTopDown().onEnter { !it.name.startsWith(".") }
            .filter { it.isFile && it.extension.lowercase() in ext && it.absolutePath !in downloaded }.map { f ->
            val base = f.nameWithoutExtension
            val (artist, title) = base.split(" - ", limit = 2).let { if (it.size == 2) it[0] to it[1] else "" to base }
            Song(id = "local:" + f.absolutePath, title = title.trim(), artist = artist.trim(), durationSec = 0,
                thumb = "", file = f.absolutePath, addedAt = f.lastModified())
        }.toList()
    }
}
