package com.flux.music

import org.json.JSONArray
import org.json.JSONObject

/** Öneri motorunun oynatıcıdan istedikleri (Android: ExoPlayer, masaüstü: mpv). */
interface QueueHost {
    fun ids(): List<String>
    fun currentId(): String?
    fun hasNext(): Boolean
    fun repeatOff(): Boolean
    fun ended(): Boolean
    /** Şarkıyı sıranın sonuna ekle; startNow ise ona geçip çal. */
    fun append(song: Song, startNow: Boolean)
    /** Oynatıcının iş parçacığında çalıştır. */
    fun post(block: () -> Unit)
}

/**
 * Tek öneri listesi: ekrandaki ÖNERİLEN ile sıraya girenler aynı. Sıranın ilk YouTube ya da
 * SoundCloud şarkısına göre oluşur (SoundCloud'da "benzer parçalar"); yeni şarkı başlatınca ya da ↻ ile yenilenir, kendi eklediğin
 * şarkılar tazeler, öneriden eklenenler tazelemez. Tür/dil düğmeleri YT Music'ten.
 * Bütün çağrılar oynatıcının iş parçacığından yapılmalı.
 */
class Suggestions(private val host: QueueHost) {
    /** Arayüzün okuduğu öneri listesi (JSON), düğmeler ve sürüm. */
    @Volatile var json = "[]"
    @Volatile var chipsJson = "{\"chips\":[],\"sel\":-1}"
    @Volatile var rev = 0L

    private val pending = ArrayList<Song>()
    private var anchor: String? = null
    private var lastIds: List<String> = emptyList()
    private val fromSuggest = HashSet<String>()
    /**
     * Son gösterilen önerilerin [songKey]'leri, eskiden yeniye. Uygulama kapansa da hatırlanır:
     * aynı şarkıdan başlayınca hep aynı öneriler gelmesin.
     */
    private val recentStore by lazy { Platform.store("suggest") }
    private val recent by lazy {
        LinkedHashSet<String>().apply {
            runCatching { JSONArray(recentStore.get("recent") ?: "[]") }.getOrNull()?.let { a -> for (i in 0 until a.length()) add(a.getString(i)) }
        }
    }

    private fun remember(songs: List<Song>) {
        for (k in songs.map(::keyOf)) { recent.remove(k); recent.add(k) }
        while (recent.size > 300) recent.remove(recent.first())
        recentStore.put("recent", JSONArray(recent.toList()).toString())
    }

    private var chips = JSONArray()
    private var chipSel = -1
    @Volatile private var busy = false
    @Volatile private var wantSkip = false

    private fun on() = Prefs.get("radio") == "true"
    private fun radioOn() = on() && host.repeatOff()

    private fun publish() {
        val arr = JSONArray()
        pending.forEach { arr.put(it.uiJson().put("kind", "song")) }
        json = arr.toString()
        chipsJson = JSONObject().put("chips", chips).put("sel", chipSel).toString()
        rev++
    }

    /** Sıra değişti, şarkı geçti, sıra bitti ya da tekrar değişti. */
    fun onQueueChanged() {
        if (!on()) return
        val ids = host.ids()
        val prev = lastIds.toSet()
        lastIds = ids
        val first = ids.firstOrNull(::isSeed)
        if (first != anchor) {
            anchor = first
            pending.clear(); fromSuggest.clear()
            chips = JSONArray(); chipSel = -1
            publish()
            if (first != null) fetch(listOf(first), replace = true)
            return
        }
        val pendingIds = pending.map { it.id }.toSet()
        val added = ids.filter { it !in prev }
        added.filter { it in pendingIds }.forEach { fromSuggest.add(it) }
        val userAdded = added.filter { isSeed(it) && it !in pendingIds && it !in fromSuggest }
        val have = ids.toSet()
        if (pending.removeAll { it.id in have }) publish()
        if (userAdded.isNotEmpty() && prev.isNotEmpty()) {
            val cur = host.currentId()?.takeIf(::isSeed)
            fetch((userAdded.takeLast(2) + listOfNotNull(cur)).distinct(), replace = true)
            return
        }
        if (!radioOn() || ids.isEmpty() || host.hasNext()) return
        if (host.ended()) {
            if (pending.isNotEmpty()) appendOne(true) else fetch(seeds(), replace = false)
        }
    }

    /** Çalarken saniyede bir: son şarkının bitmesine 30 sn kala sıradaki öneriyi koy. */
    fun nearEnd(playing: Boolean, durMs: Long, posMs: Long) {
        if (!playing || !radioOn() || host.hasNext() || durMs <= 0) return
        if (durMs - posMs > 30_000) return // oynatıcı önceden yükleyebilsin
        if (pending.isNotEmpty()) appendOne(false) else fetch(seeds(), replace = false)
    }

    /** Tohum: çalan şarkı + sıradan rastgele birkaç şarkı; hepsi çalanın kaynağından (YouTube / SoundCloud). */
    private fun seeds(): List<String> {
        val cur = host.currentId()?.takeIf(::isSeed)
        val src = (cur ?: anchor)?.substringBefore(':') ?: "yt"
        val same = host.ids().filter { it.startsWith("$src:") }
        return (listOfNotNull(cur) + same.shuffled()).distinct().take(3)
    }

    fun canSkip() = radioOn() && !host.hasNext() && host.ids().isNotEmpty()

    /** Son şarkıdayken ⏭: önerilerden sıradakini çal. */
    fun skip() {
        if (pending.isNotEmpty()) { appendOne(true); return }
        wantSkip = true
        fetch(seeds(), replace = false)
    }

    /** ↻: farklı tohumlarla yeni öneriler (gösterilmişleri atlayarak). */
    fun refresh() {
        if (anchor == null) anchor = host.ids().firstOrNull(::isSeed)
        val old = pending.toList()
        remember(old)
        pending.clear()
        publish()
        // Aynı tohumun radyosu hep aynı ~50 şarkı: eski önerilerden ikisini de tohum yap.
        val fresh = old.shuffled().take(2).map { it.id }
        fetch((if (fresh.isEmpty()) seeds() else seeds().take(1) + fresh).distinct(), replace = true)
    }

    /** Tür / dil düğmesi (-1: hepsi). */
    fun setChip(i: Int) {
        chipSel = if (i in 0 until chips.length()) i else -1
        pending.clear()
        publish()
        fetch(seeds(), replace = true)
    }

    private fun fetch(seedIds: List<String>, replace: Boolean) {
        if (busy || !Net.online() || seedIds.isEmpty()) return
        busy = true
        val forAnchor = anchor
        val chip = if (chipSel >= 0) chips.optJSONObject(chipSel) else null
        Thread {
            try {
                var newChips: JSONArray? = null
                val lists = (if (chip != null && seedIds.first().startsWith("yt:")) {
                    listOf(YtAccount.radioPanel(seedIds.first().removePrefix("yt:"), chip).optJSONArray("songs") ?: JSONArray())
                } else seedIds.mapIndexedNotNull { i, sid ->
                    runCatching {
                        if (sid.startsWith("sc:")) return@runCatching Sc.related(sid.removePrefix("sc:"))
                        val r = YtAccount.radioPanel(sid.removePrefix("yt:"))
                        if (i == 0) newChips = r.optJSONArray("chips")
                        r.optJSONArray("songs") ?: JSONArray()
                    }.getOrNull()
                })
                    // YouTube aynı şarkıya hep aynı listeyi aynı sırayla veriyor.
                    .map { a -> (0 until a.length()).mapNotNull(a::optJSONObject).shuffled() }.toMutableList()
                // Tek tohumun havuzu dar: içinden rastgele bir şarkının radyosu da karışsın.
                if (chip == null && seedIds.size == 1) {
                    lists.firstOrNull()?.map { it.optString("id") }?.firstOrNull { it.startsWith("yt:") && it !in seedIds }?.let { id ->
                        runCatching { YtAccount.radioPanel(id.removePrefix("yt:")).optJSONArray("songs") }.getOrNull()
                            ?.let { a -> lists.add((0 until a.length()).mapNotNull(a::optJSONObject).shuffled()) }
                    }
                }
                // Tohumların radyolarını sırayla karıştır: biri baskın olmasın.
                val merged = ArrayList<Song>()
                val seen = HashSet<String>()
                val max = lists.maxOfOrNull { it.size } ?: 0
                for (k in 0 until max) for (l in lists) {
                    val o = l.getOrNull(k) ?: continue
                    val id = o.optString("id")
                    if (!isSeed(id) || id in seedIds || !seen.add(id)) continue
                    merged.add(toSong(o))
                }
                host.post {
                    if (anchor != forAnchor) return@post // bu arada yeni şarkı başlatıldı
                    newChips?.let { c -> if (c.length() > 0 && chipSel < 0) chips = c }
                    if (replace) pending.clear()
                    fill(merged)
                    publish()
                    if (wantSkip) { wantSkip = false; if (pending.isNotEmpty()) appendOne(true) }
                    else if (host.ended() && radioOn() && !host.hasNext()) appendOne(true)
                }
            } catch (e: Exception) {
                Logbook.add("ERR", "öneri alınamadı: ${e.message}")
            } finally {
                busy = false
            }
        }.start()
    }

    /**
     * Sırada ya da listede olmayanları (en çok 30) listeye koy. Yakında gösterilmiş olanlar ancak
     * yeni şarkı azsa girer, en eski gösterilen önce.
     */
    private fun fill(from: List<Song>) {
        val keys = HashSet<String>()
        host.ids().forEach { id -> Library.get(id)?.let { keys.add(keyOf(it)) } }
        pending.forEach { keys.add(keyOf(it)) }
        val (old, fresh) = from.filter { keys.add(keyOf(it)) }.partition { keyOf(it) in recent }
        pending.addAll(fresh.take(30 - pending.size))
        val age = recent.withIndex().associate { it.value to it.index }
        pending.addAll(old.sortedBy { age[keyOf(it)] }.take((10 - pending.size).coerceAtLeast(0)))
    }

    private fun appendOne(startNow: Boolean) {
        val have = host.ids().toSet()
        pending.removeAll { it.id in have }
        val next = pending.removeFirstOrNull() ?: run { publish(); return }
        publish()
        fromSuggest.add(next.id)
        remember(listOf(next))
        host.append(Library.upsert(next), startNow)
    }

    companion object {
        /** Öneri tohumu olabilir (internetten çalınan şarkı). */
        fun isSeed(id: String) = id.startsWith("yt:") || id.startsWith("sc:")

        /** Aynı şarkının farklı yüklemeleri (aynı ad + sanatçı) bir kez görünsün. */
        fun songKey(title: String, artist: String): String {
            fun n(x: String) = x.lowercase()
                .replace(Regex("\\(.*?\\)|\\[.*?\\]"), " ")
                .replace(Regex("(?i)\\b(official|video|audio|lyrics?|music|hd|4k|klip|sözleri|visuali[sz]er|remaster(ed)?)\\b"), " ")
                .replace(Regex("[^\\p{L}\\p{N}]+"), " ").trim()
            val by = n(artist.split(",", "&", " ve ", " feat", " ft.").first())
            // Klip yüklemeleri: "Sanatçı - Şarkı (Official Music Video)" ile "Şarkı" aynı.
            val (l, r) = title.split(Regex("\\s[-–—]\\s"), 2).takeIf { it.size == 2 && n(it[0]).isNotEmpty() && n(it[1]).isNotEmpty() }
                ?: return n(title) + "|" + by
            return if (n(r) == by) n(l) + "|" + by else n(r) + "|" + n(l.split(",", "&", " ve ", " feat", " ft.").first())
        }

        private fun keyOf(s: Song) = songKey(s.title, s.artist)

        private fun toSong(o: JSONObject) = Song(
            id = o.getString("id"),
            title = o.optString("title", "?"),
            artist = o.optString("artist", ""),
            durationSec = o.optLong("dur", 0),
            thumb = o.optString("thumb", ""),
        )
    }
}
