package com.flux.music

import org.json.JSONArray
import org.json.JSONObject
import org.schabi.newpipe.extractor.services.soundcloud.SoundcloudParsingHelper
import okhttp3.MediaType.Companion.toMediaType
import java.io.IOException

/**
 * SoundCloud hesabı ve akışları: soundcloud.com'un kendi giriş sayfasından alınan
 * oturum anahtarıyla (oauth_token çerezi) api-v2.soundcloud.com'a istek atar.
 * Şifre uygulamaya hiç gelmez.
 *
 * Şarkı kimlikleri "sc:<parçaId>". Eşitleme: beğenilenler + kitaplıktaki listeler.
 */
object Sc {
    private const val API = "https://api-v2.soundcloud.com"

    private lateinit var sp: KeyValue

    @Volatile var rev = 0L
        private set
    @Volatile var syncing = ""
        private set

    fun init() {
        sp = Platform.store("soundcloud")
    }

    private val token get() = sp.get("token") ?: ""
    val loggedIn get() = token.isNotEmpty()

    /** Anahtarı kaydet ve profili çekerek doğrula; geçersizse kaydetme. */
    fun save(oauthToken: String) {
        sp.put("token", oauthToken)
        try {
            fetchInfo()
        } catch (e: Exception) {
            sp.clear()
            rev++
            throw IOException("SoundCloud girişi doğrulanamadı: ${e.message}")
        }
        rev++
        Logbook.add("SYS", "SoundCloud hesabına giriş yapıldı")
    }

    fun logout() {
        sp.clear()
        rev++
        Logbook.add("SYS", "SoundCloud hesabından çıkış yapıldı")
    }

    fun json(): JSONObject = JSONObject()
        .put("loggedIn", loggedIn)
        .put("name", sp.get("name") ?: "")
        .put("handle", sp.get("handle") ?: "")
        .put("photo", sp.get("photo") ?: "")
        .put("syncedAt", sp.get("syncedAt")?.toLongOrNull() ?: 0L)

    // --- istek -------------------------------------------------------------------------

    private fun clientId(): String = SoundcloudParsingHelper.clientId()

    private fun get(pathOrUrl: String): JSONObject = req("GET", pathOrUrl)

    /** api-v2 isteği; yazma işlemleri (beğen, yorum) giriş ister. */
    private fun req(method: String, pathOrUrl: String, body: JSONObject? = null): JSONObject {
        val base = if (pathOrUrl.startsWith("http")) pathOrUrl else API + pathOrUrl
        val url = base + (if ('?' in base) "&" else "?") + "client_id=" + clientId()
        val rb = when {
            body != null -> okhttp3.RequestBody.create("application/json; charset=utf-8".toMediaType(), body.toString())
            method == "GET" || method == "DELETE" -> null
            else -> okhttp3.RequestBody.create(null, ByteArray(0))
        }
        val b = okhttp3.Request.Builder().url(url).method(method, rb).header("User-Agent", Net.UA)
            .header("Origin", "https://soundcloud.com").header("Referer", "https://soundcloud.com/")
        if (loggedIn) b.header("Authorization", "OAuth $token")
        else if (method != "GET") throw IOException("önce SoundCloud'a giriş yap")
        val request = b.build()
        val response = if (Net.torEnabled) {
            try {
                Net.viaTor().newCall(request).execute()
            } catch (torErr: Exception) {
                Logbook.add("WARN", "Tor bağlantısı başarısız, doğrudan deneniyor: ${torErr.message}")
                Net.client.newCall(request).execute()
            }
        } else {
            Net.viaProxy().newCall(request).execute()
        }
        response.use { r ->
            if (r.code == 401 && loggedIn) {
                Logbook.add("ERR", "SoundCloud oturumu geçersiz, tekrar giriş yap")
                throw IOException("SoundCloud oturumu sona ermiş: tekrar giriş yap")
            }
            if (!r.isSuccessful) throw IOException("SoundCloud HTTP ${r.code}")
            val text = r.body?.string().orEmpty().trim()
            if (text.isEmpty()) return JSONObject()
            return if (text.startsWith("[")) JSONObject().put("collection", JSONArray(text)) else JSONObject(text)
        }
    }

    fun fetchInfo() {
        val me = get("/me")
        sp.put("id", me.optLong("id").toString())
        sp.put("name", me.optString("full_name").ifBlank { me.optString("username") })
        sp.put("handle", me.optString("permalink").let { if (it.isEmpty()) "" else "@$it" })
        sp.put("photo", big(me.optString("avatar_url")))
        rev++
    }

    private fun myId(): String = sp.get("id")?.takeIf { it != "0" } ?: run { fetchInfo(); sp.get("id") ?: throw IOException("profil yok") }

    // --- parçalar ------------------------------------------------------------------------

    /** Küçük kapak adresini büyüt ("-large" 100px → 500px). */
    private fun big(u: String) = u.replace("-large.", "-t500x500.").replace("-small.", "-t500x500.")

    /** Tam parça nesnesi → Song. Eksik (sadece kimlikli) nesnelerde null. */
    fun song(t: JSONObject): Song? {
        val id = t.optLong("id").takeIf { it > 0 } ?: return null
        val title = t.optString("title").ifBlank { return null }
        val user = t.optJSONObject("user")
        val art = t.optString("artwork_url").takeIf { it.isNotBlank() && it != "null" }
            ?: user?.optString("avatar_url")?.takeIf { it.isNotBlank() && it != "null" } ?: ""
        return Song(
            id = "sc:$id",
            title = title,
            artist = t.optJSONObject("publisher_metadata")?.optString("artist")?.ifBlank { null }
                ?: user?.optString("username") ?: "",
            durationSec = t.optLong("full_duration", t.optLong("duration")) / 1000,
            thumb = big(art),
        )
    }

    /** Liste nesnelerindeki eksik parçaları (sadece id) toplu doldur, sırayı koru. */
    private fun fill(tracks: JSONArray): List<Song> {
        val full = HashMap<Long, Song>()
        val missing = ArrayList<Long>()
        for (i in 0 until tracks.length()) {
            val t = tracks.optJSONObject(i) ?: continue
            val s = song(t)
            if (s != null) full[t.optLong("id")] = s else t.optLong("id").takeIf { it > 0 }?.let { missing.add(it) }
        }
        for (chunk in missing.chunked(50)) {
            val r = get("/tracks?ids=" + chunk.joinToString(","))
            val arr = r.optJSONArray("collection") ?: continue
            for (i in 0 until arr.length()) arr.optJSONObject(i)?.let { t -> song(t)?.let { full[t.optLong("id")] = it } }
        }
        return (0 until tracks.length()).mapNotNull { i -> tracks.optJSONObject(i)?.optLong("id")?.let { full[it] } }
    }

    /** next_href'leri izleyerek koleksiyonu topla. */
    private fun collect(first: String, limit: Int = 5000, each: (JSONObject) -> Unit) {
        var url: String? = first
        var n = 0
        while (url != null && n < limit) {
            val r = get(url)
            val arr = r.optJSONArray("collection") ?: break
            for (i in 0 until arr.length()) { arr.optJSONObject(i)?.let(each); n++ }
            url = r.optString("next_href").takeIf { it.isNotBlank() && it != "null" }
        }
    }

    fun likes(): List<Song> {
        val out = LinkedHashMap<String, Song>()
        collect("/users/${myId()}/track_likes?limit=200&linked_partitioning=1") { o ->
            o.optJSONObject("track")?.let { song(it) }?.let { out[it.id] = it }
        }
        return out.values.toList()
    }

    /** SoundCloud'da parça ara (giriş gerekmez). */
    /** Parça satırı (arama, akış): şarkı + dinlenme/beğeni/yorum sayıları, dalga formu, önizleme durumu. */
    fun trackJson(t: JSONObject): JSONObject? {
        val s = song(t) ?: return null
        return s.uiJson().put("kind", "song")
            .put("plays", t.optLong("playback_count")).put("likes", t.optLong("likes_count"))
            .put("reposts", t.optLong("reposts_count")).put("comments", t.optLong("comment_count"))
            .put("genre", opt(t, "genre")).put("created", opt(t, "created_at"))
            .put("waveform", opt(t, "waveform_url")).put("user", opt(t.optJSONObject("user"), "username"))
            .put("userId", t.optJSONObject("user")?.optLong("id") ?: 0)
            .put("limited", limited(t) ?: JSONObject.NULL)
    }

    private fun userJson(u: JSONObject) = JSONObject().put("kind", "artist").put("artist", "sc:" + u.optLong("id"))
        .put("title", opt(u, "username")).put("subs", u.optLong("followers_count")).put("thumb", big(opt(u, "avatar_url")))
        .put("city", opt(u, "city")).put("tracks", u.optLong("track_count")).put("verified", u.optBoolean("verified"))

    private fun listJson(p: JSONObject) = JSONObject().put("kind", "list").put("url", "sc:" + p.optLong("id")).put("title", opt(p, "title"))
        .put("artist", opt(p.optJSONObject("user"), "username")).put("count", p.optInt("track_count"))
        .put("thumb", big(opt(p, "artwork_url").ifEmpty { opt(p.optJSONObject("user"), "avatar_url") }))
        .put("album", p.optBoolean("is_album")).put("likes", p.optLong("likes_count"))

    /** SoundCloud'daki gibi "her şey" araması: {users:[…], items:[parça | liste]}. */
    fun searchAll(q: String): JSONObject {
        val r = get("/search?q=" + java.net.URLEncoder.encode(q, "UTF-8") + "&limit=40")
        val users = JSONArray()
        val items = JSONArray()
        val arr = r.optJSONArray("collection") ?: JSONArray()
        for (i in 0 until arr.length()) {
            val o = arr.optJSONObject(i) ?: continue
            when (o.optString("kind")) {
                "user" -> users.put(userJson(o))
                "track" -> trackJson(o)?.let { items.put(it) }
                "playlist" -> items.put(listJson(o))
            }
        }
        return JSONObject().put("users", users).put("items", items).put("total", r.optLong("total_results"))
    }

    fun search(q: String, limit: Int = 30): List<Song> {
        val r = get("/search/tracks?q=" + java.net.URLEncoder.encode(q, "UTF-8") + "&limit=$limit")
        val arr = r.optJSONArray("collection") ?: return emptyList()
        return (0 until arr.length()).mapNotNull { arr.optJSONObject(it)?.let { t -> song(t) } }
    }

    data class ScList(val id: String, val name: String, val thumb: String)

    /** Kitaplıktaki listeler (kendi listelerin + beğendiğin listeler/albümler). */
    fun playlists(): List<ScList> {
        val out = LinkedHashMap<String, ScList>()
        collect("/me/library/all?limit=50&linked_partitioning=1") { o ->
            val p = o.optJSONObject("playlist") ?: o.optJSONObject("system_playlist") ?: return@collect
            val id = p.opt("id")?.toString()?.takeIf { it.isNotBlank() } ?: return@collect
            if (p.optString("kind") == "system-playlist") return@collect // "Weekly" vb. kişisel karışıklar: id'leri değişiyor
            val art = p.optString("artwork_url").takeIf { it.isNotBlank() && it != "null" } ?: ""
            out[id] = ScList(id, p.optString("title", "liste"), big(art))
        }
        return out.values.toList()
    }

    fun playlistSongs(id: String): Pair<String?, List<Song>> {
        val p = get("/playlists/$id?representation=full")
        return p.optString("title").ifBlank { null } to fill(p.optJSONArray("tracks") ?: JSONArray())
    }

    fun syncAll(): JSONObject {
        if (!loggedIn) throw IOException("önce SoundCloud'a giriş yap")
        var songs = 0
        var lists = 0
        try {
            syncing = "beğenilenler"
            val liked = likes()
            Library.upsertAll(liked)
            Library.syncPlaylist("sc:likes", "SoundCloud beğenilenler", liked.map { it.id })
            songs += liked.size; lists++
            val pls = playlists()
            for ((i, l) in pls.withIndex()) {
                syncing = "${i + 1}/${pls.size} · ${l.name}"
                songs += runCatching { syncOne(l.id, l.name, l.thumb.ifEmpty { null }) }
                    .onFailure { Logbook.add("ERR", "SoundCloud listesi alınamadı (${l.name}): ${it.message}") }
                    .getOrDefault(0)
                lists++
            }
        } finally {
            syncing = ""
        }
        sp.put("syncedAt", System.currentTimeMillis().toString())
        rev++
        Logbook.add("SYS", "SoundCloud eşitlendi: $lists liste, $songs şarkı")
        return JSONObject().put("lists", lists).put("songs", songs)
    }

    fun syncOne(listId: String, name: String?, thumb: String? = null): Int {
        if (listId == "likes") {
            val liked = likes()
            Library.upsertAll(liked)
            Library.syncPlaylist("sc:likes", "SoundCloud beğenilenler", liked.map { it.id })
            return liked.size
        }
        val (title, songs) = playlistSongs(listId)
        Library.upsertAll(songs)
        Library.syncPlaylist("sc:$listId", name ?: title, songs.map { it.id }, thumb)
        return songs.size
    }

    // --- parça sayfası (SoundCloud modu) --------------------------------------------------------

    private fun opt(o: JSONObject?, k: String) = o?.optString(k)?.takeIf { it.isNotBlank() && it != "null" } ?: ""

    @Volatile private var likedIds: MutableSet<Long>? = null

    /** Beğendiğin parçaların kimlikleri (beğen düğmesi için; bir kez çekilir). */
    private fun liked(): MutableSet<Long> {
        likedIds?.let { return it }
        val set = java.util.Collections.synchronizedSet(HashSet<Long>())
        if (loggedIn) runCatching {
            val r = get("/me/track_likes/ids?limit=5000")
            val a = r.optJSONArray("collection") ?: JSONArray()
            for (i in 0 until a.length()) set.add(a.optLong(i))
        }
        likedIds = set
        return set
    }

    /** Parça sayfası: başlık, sanatçı kartı, sayılar, dalga formu adresi. */
    fun track(id: String): JSONObject {
        val t = get("/tracks/$id")
        val u = t.optJSONObject("user")
        val s = song(t)
        return JSONObject()
            .put("id", "sc:$id")
            .put("title", t.optString("title"))
            .put("artist", s?.artist ?: "")
            .put("thumb", s?.thumb ?: "")
            .put("genre", opt(t, "genre"))
            .put("created", opt(t, "created_at"))
            .put("dur", t.optLong("full_duration", t.optLong("duration")))
            .put("plays", t.optLong("playback_count"))
            .put("likes", t.optLong("likes_count"))
            .put("reposts", t.optLong("reposts_count"))
            .put("comments", t.optLong("comment_count"))
            .put("commentable", t.optBoolean("commentable", true))
            .put("url", opt(t, "permalink_url"))
            .put("desc", opt(t, "description"))
            .put("liked", liked().contains(id.toLongOrNull() ?: -1))
            .put("loggedIn", loggedIn)
            .put("me", JSONObject().put("name", sp.get("name") ?: "").put("photo", sp.get("photo") ?: ""))
            .put("waveform", opt(t, "waveform_url"))
            .put("limited", limited(t) ?: JSONObject.NULL)
            .put("user", JSONObject()
                .put("id", u?.optLong("id") ?: 0)
                .put("name", opt(u, "username"))
                .put("avatar", big(opt(u, "avatar_url")))
                .put("followers", u?.optLong("followers_count") ?: 0)
                .put("tracks", u?.optLong("track_count") ?: 0)
                .put("city", opt(u, "city"))
                .put("url", opt(u, "permalink_url")))
    }

    /** Dalga formu: 0..1 arası [n] çubuk. */
    fun waveform(url: String, n: Int = 180): JSONArray {
        if (!url.startsWith("https://wave.sndcdn.com/") && !url.startsWith("https://wv.sndcdn.com/")) throw IOException("dalga formu adresi tanınmadı")
        val u = url.replace(Regex("\\.png$"), ".json")
        val o = Net.client.newCall(okhttp3.Request.Builder().url(u).header("User-Agent", Net.UA).build()).execute().use { r ->
            if (!r.isSuccessful) throw IOException("dalga formu HTTP ${r.code}")
            JSONObject(r.body?.string() ?: "{}")
        }
        val samples = o.optJSONArray("samples") ?: JSONArray()
        val h = o.optDouble("height", 140.0).takeIf { it > 0 } ?: 140.0
        val out = JSONArray()
        val len = samples.length()
        if (len == 0) return out
        for (i in 0 until n) {
            val a = i * len / n
            val b = maxOf(a + 1, (i + 1) * len / n)
            var m = 0.0
            for (j in a until minOf(b, len)) m = maxOf(m, samples.optDouble(j))
            out.put(((m / h) * 1000).toInt() / 1000.0)
        }
        return out
    }

    /** Zamanlı yorumlar (en yeniler önce). */
    fun comments(id: String): JSONArray {
        val out = JSONArray()
        var url: String? = "/tracks/$id/comments?threaded=0&filter_replies=0&limit=200&linked_partitioning=1"
        var pages = 0
        while (url != null && pages++ < 3) {
            val r = get(url)
            val a = r.optJSONArray("collection") ?: break
            for (i in 0 until a.length()) {
                val c = a.optJSONObject(i) ?: continue
                val u = c.optJSONObject("user")
                out.put(JSONObject().put("id", c.optLong("id")).put("body", opt(c, "body"))
                    .put("at", c.optLong("timestamp", -1)).put("created", opt(c, "created_at"))
                    .put("user", opt(u, "username")).put("avatar", opt(u, "avatar_url")))
            }
            url = r.optString("next_href").takeIf { it.isNotBlank() && it != "null" }
        }
        return out
    }

    fun like(id: String, on: Boolean) {
        val me = myId()
        req(if (on) "PUT" else "DELETE", "/users/$me/track_likes/$id")
        id.toLongOrNull()?.let { if (on) liked().add(it) else liked().remove(it) }
        Library.get("sc:$id")?.let { Library.setLiked(it.id, on) }
        Logbook.add("SYS", "SoundCloud: parça " + if (on) "beğenildi" else "beğeni kaldırıldı")
    }

    fun comment(id: String, body: String, atMs: Long): JSONObject {
        if (body.isBlank()) throw IOException("yorum boş")
        val c = req("POST", "/tracks/$id/comments",
            JSONObject().put("comment", JSONObject().put("body", body.take(1000)).put("timestamp", atMs.coerceAtLeast(0))))
        Logbook.add("SYS", "SoundCloud: yorum gönderildi")
        return c
    }

    // --- arama / ana sayfa / akış ----------------------------------------------------------

    /** filter: songs | playlists | artists. Biçim YouTube aramasıyla aynı. */
    fun searchJson(q: String, filter: String): JSONArray {
        val enc = java.net.URLEncoder.encode(q, "UTF-8")
        val out = JSONArray()
        when (filter) {
            "playlists", "albums" -> {
                val a = get("/search/" + (if (filter == "albums") "albums" else "playlists_without_albums") + "?q=$enc&limit=30").optJSONArray("collection") ?: JSONArray()
                for (i in 0 until a.length()) a.optJSONObject(i)?.let { p -> out.put(listJson(p)) }
            }
            "artists" -> {
                val a = get("/search/users?q=$enc&limit=30").optJSONArray("collection") ?: JSONArray()
                for (i in 0 until a.length()) a.optJSONObject(i)?.let { u -> out.put(userJson(u)) }
            }
            else -> {
                val a = get("/search/tracks?q=$enc&limit=30").optJSONArray("collection") ?: JSONArray()
                for (i in 0 until a.length()) a.optJSONObject(i)?.let { t -> trackJson(t)?.let { out.put(it) } }
            }
        }
        return out
    }

    /** Liste aç: {name, songs}. */
    fun openList(id: String): JSONObject {
        val (name, songs) = playlistSongs(id)
        return JSONObject().put("name", name ?: "liste").put("songs", JSONArray().apply { songs.forEach { put(it.uiJson()) } })
    }

    /** Sanatçı sayfası (YouTube sanatçısıyla aynı biçim). */
    fun artist(id: String): JSONObject {
        val u = get("/users/$id")
        val songs = JSONArray()
        collect("/users/$id/toptracks?limit=20&linked_partitioning=1", limit = 20) { t -> song(t)?.let { songs.put(it.uiJson()) } }
        val lists = JSONArray()
        runCatching {
            collect("/users/$id/playlists_without_albums?limit=20&linked_partitioning=1", limit = 20) { p ->
                lists.put(JSONObject().put("kind", "list").put("list", "sc:" + p.optLong("id")).put("title", opt(p, "title"))
                    .put("artist", p.optInt("track_count").toString() + " parça").put("thumb", big(opt(p, "artwork_url"))))
            }
        }
        return JSONObject().put("name", opt(u, "username")).put("thumb", big(opt(u, "avatar_url")))
            .put("songs", songs).put("songsTitle", "Popüler parçalar").put("listsTitle", "Listeler")
            .put("lists", lists).put("all", JSONObject.NULL)
    }

    /** Akış: takip ettiklerinin paylaşımları ve repostları. [{song…, by, repost}] */
    fun feed(limit: Int = 40): JSONArray {
        val out = JSONArray()
        if (!loggedIn) return out
        val r = get("/stream?limit=$limit")
        val a = r.optJSONArray("collection") ?: return out
        for (i in 0 until a.length()) {
            val it = a.optJSONObject(i) ?: continue
            val t = it.optJSONObject("track") ?: continue
            val j = trackJson(t) ?: continue
            out.put(j.put("by", opt(it.optJSONObject("user"), "username")).put("repost", it.optString("type").contains("repost")))
        }
        return out
    }

    /** SoundCloud modunun ana sayfası (YT ana sayfasıyla aynı biçim). */
    fun home(): JSONArray {
        val out = JSONArray()
        fun sec(title: String, strap: String, items: JSONArray) {
            if (items.length() > 0) out.put(JSONObject().put("title", title).put("strap", strap).put("rows", false).put("items", items))
        }
        if (loggedIn) {
            runCatching { sec("Akışından", "takip ettiklerin", feed(30)) }
            runCatching {
                val items = JSONArray()
                collect("/users/${myId()}/track_likes?limit=24&linked_partitioning=1", limit = 24) { o ->
                    o.optJSONObject("track")?.let { song(it) }?.let { items.put(it.uiJson().put("kind", "song")) }
                }
                sec("Beğendiklerin", sp.get("name") ?: "", items)
            }
            runCatching {
                val items = JSONArray()
                for (l in playlists().take(24)) items.put(JSONObject().put("kind", "list").put("list", "sc:" + l.id).put("title", l.name).put("artist", "liste").put("thumb", l.thumb))
                sec("Listelerin", "kitaplık", items)
            }
        }
        // Keşfet: SoundCloud'un seçkileri (girişsiz de çalışır).
        runCatching {
            val r = get("/mixed-selections?limit=10")
            val a = r.optJSONArray("collection") ?: JSONArray()
            for (i in 0 until a.length()) {
                val m = a.optJSONObject(i) ?: continue
                val items = JSONArray()
                val c = m.optJSONObject("items")?.optJSONArray("collection") ?: continue
                for (j in 0 until c.length()) {
                    val p = c.optJSONObject(j) ?: continue
                    val pid = p.opt("id")?.toString() ?: continue
                    if (p.optString("kind") == "system-playlist") continue
                    items.put(JSONObject().put("kind", "list").put("list", "sc:$pid").put("title", opt(p, "title"))
                        .put("artist", opt(p.optJSONObject("user"), "username")).put("thumb", big(opt(p, "artwork_url"))))
                }
                sec(opt(m, "title").ifEmpty { "Keşfet" }, "SoundCloud", items)
            }
        }
        return out
    }

    // --- akış ------------------------------------------------------------------------------

    /** hls ise indirmek için ffmpeg gerekir; mpv ikisini de çalar. */
    data class Stream(val url: String, val suffix: String, val hls: Boolean)

    /** Parça tam çalınamıyorsa nedeni: null = çalınabilir. */
    fun blockReason(t: JSONObject): String =
        if (t.optString("monetization_model").contains("SUB_HIGH_TIER")) "SoundCloud Go+ parçası: sadece 30 sn önizleme var"
        else "bu parça bulunduğun ülkede yok (SoundCloud ülke engeli)"

    /** Arama / sayfa satırları için: SNIP = sadece önizleme, BLOCK = hiç yok. */
    fun limited(t: JSONObject): String? = when (t.optString("policy")) {
        "SNIP" -> if (t.optString("monetization_model").contains("SUB_HIGH_TIER")) "go+" else "geo"
        "BLOCK" -> "geo"
        else -> null
    }

    fun stream(trackId: String): Stream {
        val t = get("/tracks/$trackId")
        if (Net.torEnabled) {
            val auth = t.optString("track_authorization")
            val trs = t.optJSONObject("media")?.optJSONArray("transcodings")
            val torAll = trs?.let { (0 until it.length()).mapNotNull { i -> it.optJSONObject(i) }.filter { o -> o.optString("url").isNotEmpty() } } ?: emptyList()
            val encr = torAll.filter {
                !it.optString("preset").startsWith("abr") && !it.optBoolean("snipped") &&
                    (it.optJSONObject("format")?.optString("protocol") ?: "").let { p -> p.endsWith("hls") && p != "hls" }
            }
            for (enc in encr) {
                val encUrl = enc.optString("url")
                val plainUrl = encUrl.replace(Regex("/(cbc-encrypted-hls|ctr-encrypted-hls)$"), "/hls")
                    .replace(Regex("/(cbc-encrypted-hls|ctr-encrypted-hls)\\?"), "/hls?")
                if (plainUrl != encUrl) {
                    var u = plainUrl
                    if (auth.isNotEmpty()) u += (if ('?' in u) "&" else "?") + "track_authorization=" + auth
                    val resolved = runCatching { get(u).optString("url") }.getOrNull()
                    if (!resolved.isNullOrBlank()) {
                        Logbook.add("DBG", "şifresiz HLS bulundu: ${resolved.take(100)}...")
                        val m = enc.optJSONObject("format")?.optString("mime_type") ?: ""
                        val suffix = when { m.contains("mpeg") -> "mp3"; m.contains("opus") || m.contains("ogg") -> "opus"; else -> "m4a" }
                        return Stream(resolved, suffix, true)
                    }
                }
            }
            val progUrl = torAll.filter {
                !it.optString("preset").startsWith("abr") && !it.optBoolean("snipped")
            }.firstOrNull()?.let { enc ->
                val encUrl = enc.optString("url")
                val plainUrl = encUrl.replace(Regex("/(cbc-encrypted-hls|ctr-encrypted-hls)$"), "/progressive")
                    .replace(Regex("/(cbc-encrypted-hls|ctr-encrypted-hls)\\?"), "/progressive?")
                if (plainUrl != encUrl) {
                    var u = plainUrl
                    if (auth.isNotEmpty()) u += (if ('?' in u) "&" else "?") + "track_authorization=" + auth
                    runCatching { get(u).optString("url") }.getOrNull()?.takeIf { it.isNotBlank() }
                } else null
            }
            if (progUrl != null) {
                Logbook.add("DBG", "şifresiz progressive bulundu: ${progUrl.take(100)}...")
                return Stream(progUrl, "mp3", false)
            }
            Logbook.add("DBG", "şifresiz akış bulunamadı, şifreli akışla devam ediliyor")
        }
        val auth = t.optString("track_authorization")
        val trs = t.optJSONObject("media")?.optJSONArray("transcodings") ?: throw IOException("SoundCloud: akış yok")
        val all = (0 until trs.length()).mapNotNull { trs.optJSONObject(it) }.filter { it.optString("url").isNotEmpty() }
        if (all.isEmpty()) throw IOException("SoundCloud: bu parça çalınamıyor")
        fun proto(o: JSONObject) = o.optJSONObject("format")?.optString("protocol") ?: ""
        fun mime(o: JSONObject) = o.optJSONObject("format")?.optString("mime_type") ?: ""
        for (tr in all) Logbook.add("DBG", "transcoding: preset=${tr.optString("preset")} proto=${proto(tr)} mime=${mime(tr)} snipped=${tr.optBoolean("snipped")}")
        Logbook.add("DBG", "policy=${t.optString("policy")} tor=${Net.torEnabled}")
        val usable = all.filter {
            !it.optString("preset").startsWith("abr") &&
                proto(it).let { p -> p == "progressive" || p.endsWith("hls") }
        }
        val full = usable.filter { !it.optBoolean("snipped") }
        val candidates = full.ifEmpty { usable }
        if (candidates.isEmpty()) throw IOException("SoundCloud: bu parça için çalınabilir akış yok")
        return resolveStream(candidates, auth)
    }

    private fun resolveStream(candidates: List<JSONObject>, auth: String): Stream {
        fun proto(o: JSONObject) = o.optJSONObject("format")?.optString("protocol") ?: ""
        fun mime(o: JSONObject) = o.optJSONObject("format")?.optString("mime_type") ?: ""
        fun bitrate(o: JSONObject) = Regex("(\\d+)k").find(o.optString("preset"))?.groupValues?.get(1)?.toIntOrNull() ?: 0
        fun codecRank(o: JSONObject) = mime(o).let { m -> when { m.contains("mp4a") || m.contains("mp4") -> 3; m == "audio/mpeg" -> 2; else -> 1 } }
        val pick = candidates.firstOrNull { proto(it) == "progressive" }
            ?: candidates.sortedWith(compareByDescending<JSONObject> { it.optString("quality") == "hq" }
                .thenByDescending { codecRank(it) }.thenByDescending { bitrate(it) }).first()
        var u = pick.optString("url")
        if (auth.isNotEmpty()) u += (if ('?' in u) "&" else "?") + "track_authorization=" + auth
        val url = get(u).optString("url").ifBlank { throw IOException("SoundCloud: akış adresi alınamadı") }
        Logbook.add("DBG", "stream url: ${url.take(120)}... proto=${proto(pick)}")
        val m = mime(pick)
        val suffix = when {
            m.contains("mpeg") -> "mp3"
            m.contains("opus") || m.contains("ogg") -> "opus"
            else -> "m4a"
        }
        return Stream(url, suffix, proto(pick).endsWith("hls"))
    }
}
