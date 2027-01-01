package com.flux.music

import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import java.util.TreeMap

/**
 * Dinleme istatistikleri: neyi, ne zaman, ne kadar dinledin. Kurallar bilgisayardakiyle aynı
 * (native/src/stats.rs); birini değiştirince ötekini de değiştir.
 *
 * plays.jsonl'de her satır bir kayıt; aynı dinlemenin (cihaz + başlangıç) sonraki satırı öncekinin yerine
 * geçer. Süren dinleme plays.open'da durur: uygulama öldürülürse en çok son 10 saniyesi kaybolur.
 *
 * Her kaydı onu sayan cihaz yazar ve her değişiklikte sıradaki rev'i verir. Öteki cihaz "sendekinin
 * sonuncusu şu" der, sonrası gönderilir ([Sync]); aynı kayıt iki kez gelse de sonuç değişmez.
 */
object Stats {
    /** Bundan kısası şarkı atlarken geçilmiştir, hiç yazılmaz. */
    private const val LEAST = 5_000L
    /** Bu kadar ya da şarkının yarısı duyulduysa "bir kez dinlendi" sayılır. */
    private const val PLAYED = 30_000L
    private const val DAY = 86_400_000L

    val MONTHS = listOf("Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık")
    private val SHORT_DAYS = listOf("Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz")

    /** Dosyadaki ve cihazlar arasında giden kayıt (alan adları stats.rs'teki Row ile aynı). */
    data class Row(
        val dev: String, val rev: Long, val at: Long, val ms: Long, val counted: Boolean,
        val song: String, val title: String, val artist: String,
    ) {
        fun json(): JSONObject = JSONObject().put("dev", dev).put("rev", rev).put("at", at).put("ms", ms).put("counted", counted)
            .put("song", song).put("title", title).put("artist", artist)

        companion object {
            fun of(o: JSONObject) = Row(
                o.getString("dev"), o.getLong("rev"), o.getLong("at"), o.getLong("ms"), o.getBoolean("counted"),
                o.getString("song"), o.getString("title"), o.getString("artist"),
            )
        }
    }

    private class Open(val song: String, var turn: Int, val at: Long, var dur: Long) {
        var ms = 0L
        var saved = 0L
        var counted = false
    }

    private lateinit var file: File
    private lateinit var openFile: File
    private var cur: Open? = null
    private var last = 0L
    /** Cihaz → ondan alınan son rev. */
    private val seen = TreeMap<String, Long>()
    /** Geçmişin silindiği an; öncesindeki dinlemeler hiçbir cihazda sayılmaz. */
    @Volatile var cleared = 0L
        private set
    /** Bu cihazın kimliği. */
    lateinit var device: String
        private set
    /** Kayıtlar değiştikçe değişir. */
    @Volatile var rev = 0L
        private set
    /** Gönderilecek yeni kayıt var. */
    @Volatile var onChange: () -> Unit = {}

    @Synchronized
    fun init(dir: File, id: String) {
        file = File(dir, "plays.jsonl")
        openFile = File(dir, "plays.open")
        device = id
        cur = null
        last = 0
        cleared = 0
        seen.clear()
        val lines = if (file.exists()) file.readLines() else emptyList()
        for (l in lines) {
            val o = runCatching { JSONObject(l) }.getOrNull() ?: continue
            if (o.has("cleared")) {
                cleared = maxOf(cleared, o.getLong("cleared"))
                o.getJSONObject("seen").let { s -> for (k in s.keys()) saw(k, s.getLong(k)) }
            } else runCatching { Row.of(o) }.onSuccess { saw(it.dev, it.rev) }
        }
        val rows = fold(lines)
        // Yarım yazılmış satır sonrakiyle birleşmesin; eskimiş satırlar da birikmesin.
        if (lines.size > rows.size * 2 + 500 || file.exists() && file.length() > 0 && !endsWithNewline()) write { rewrite(rows) }
        if (openFile.exists()) {
            runCatching { Row.of(JSONObject(openFile.readText())) }.onSuccess { publish(it) }
            openFile.delete()
        }
        touch()
    }

    private fun endsWithNewline() = java.io.RandomAccessFile(file, "r").use { it.seek(it.length() - 1); it.read() == 10 }

    private fun saw(dev: String, r: Long) { if (r > (seen[dev] ?: 0)) seen[dev] = r }

    private fun touch() { rev = seen.values.sum() + cleared }

    /**
     * Çalarken saniyede bir. [turn] her yeni çalmada değişir, [clock] geri gitmeyen saat (ms).
     */
    @Synchronized
    fun tick(id: String?, turn: Int, playing: Boolean, pos: Long, dur: Long, clock: Long) {
        // Saat uzun durduysa (telefon uyudu) aradaki süre dinlenmedi.
        val gone = if (last == 0L) 0 else (clock - last).coerceIn(0, 2000)
        last = clock
        cur?.let { o ->
            if (o.song != id || o.turn != turn) {
                // Kopan bağlantı aynı şarkıyı ortasından yeniden yükler: aynı dinleme.
                if (o.song == id && pos > LEAST) o.turn = turn else finish()
            }
        }
        if (id == null || !playing) return
        val o = cur ?: Open(id, turn, System.currentTimeMillis(), dur).also { cur = it }
        o.ms += gone
        o.dur = dur
        if (o.ms >= LEAST && (o.saved == 0L || o.ms - o.saved >= 10_000)) save(o, false)
    }

    /** Süren dinlemeyi kapat. */
    @Synchronized
    fun finish() {
        val o = cur ?: return
        cur = null
        if (o.ms < LEAST) return
        save(o, true)
        openFile.delete()
    }

    /** Diğer cihazlara dinleme sayılınca ve bitince gider; aradaki süre yalnız buraya yazılır. */
    private fun save(o: Open, done: Boolean) {
        val s = Library.get(o.song)
        val counted = o.ms >= PLAYED || o.dur > 0 && o.ms * 2 >= o.dur
        val row = Row(device, 0, o.at, o.ms, counted, o.song, s?.title ?: "", s?.artist ?: "")
        write { openFile.writeText(row.json().toString()) }
        if (done || counted != o.counted) publish(row)
        o.saved = o.ms
        o.counted = counted
    }

    private fun publish(r: Row) {
        if (r.at <= cleared) return
        saw(device, (seen[device] ?: 0) + 1)
        append(listOf(r.copy(dev = device, rev = seen.getValue(device))))
        touch()
        onChange()
    }

    private fun append(rows: List<Row>) = write { file.appendText(rows.joinToString("") { it.json().toString() + "\n" }) }

    private fun rewrite(rows: Collection<Row>) {
        val tmp = File(file.path + ".tmp")
        val head = JSONObject().put("cleared", cleared).put("seen", JSONObject(seen as Map<*, *>))
        tmp.writeText(head.toString() + "\n" + rows.joinToString("") { it.json().toString() + "\n" })
        if (!moveOver(tmp, file)) error("dosya taşınamadı")
    }

    private fun write(work: () -> Unit) {
        runCatching(work).onFailure { Logbook.add("ERR", "istatistik yazılamadı: ${it.message}") }
    }

    /** Aynı dinlemenin son hâli kalır. */
    private fun fold(lines: List<String>): Collection<Row> {
        val out = LinkedHashMap<String, Row>()
        for (l in lines) {
            val r = runCatching { Row.of(JSONObject(l)) }.getOrNull() ?: continue
            if (r.at <= cleared) continue
            val k = r.dev + "|" + r.at
            val old = out[k]
            if (old == null || r.rev >= old.rev) out[k] = r
        }
        return out.values
    }

    private fun lines(): List<String> = if (file.exists()) file.readLines() else emptyList()

    /** Bütün geçmişi sil; eşleşen cihazlarda da silinir. */
    fun clear() { clearUntil(System.currentTimeMillis()) }

    /** Yeni bir silme ise true. */
    @Synchronized
    fun clearUntil(time: Long): Boolean {
        // Saati ileri kalmış bir cihaz gelecekteki dinlemeleri de yutmasın.
        val at = minOf(time, System.currentTimeMillis() + DAY)
        if (at <= cleared) return false
        cleared = at
        if (cur?.let { it.at <= at } == true) { cur = null; openFile.delete() }
        rewrite(fold(lines()))
        touch()
        onChange()
        return true
    }

    @Synchronized
    fun have(): Map<String, Long> = TreeMap(seen)

    /** Karşıdakinde olmayan kayıtlar; her cihazınki eskiden yeniye. */
    @Synchronized
    fun rowsAfter(theirs: Map<String, Long>): List<Row> {
        if (seen.all { (d, r) -> r <= (theirs[d] ?: 0) }) return emptyList()
        return fold(lines()).filter { it.rev > (theirs[it.dev] ?: 0) }.sortedWith(compareBy({ it.dev }, { it.rev }))
    }

    /** Başka cihazdan gelenleri ekle; yeni bir şey varsa true. */
    @Synchronized
    fun merge(rows: List<Row>): Boolean {
        val new = rows.filter { r ->
            (r.dev.isNotEmpty() && r.at > 0 && r.ms in 0..DAY && r.rev > (seen[r.dev] ?: 0)).also { if (it) saw(r.dev, r.rev) }
        }
        if (new.isEmpty()) return false
        // Silinmişlerin yalnız rev'i işe yarar; dosyada dursun ki yeniden istenmesin.
        append(new)
        touch()
        onChange()
        return true
    }

    // --- sayfa ---------------------------------------------------------------------------------

    class Play(val song: String, val title: String, val artist: String, val ms: Long, val counted: Boolean, val day: LocalDate, val hour: Int)

    private fun play(r: Row): Play {
        val t = Instant.ofEpochMilli(r.at).atZone(ZoneId.systemDefault())
        return Play(r.song, r.title, r.artist, r.ms, r.counted, t.toLocalDate(), t.hour)
    }

    /** [range]: week | month | year | all */
    // shortcut: her açılışta bütün dosya okunur; yüz binlerce dinlemede yavaşlarsa SQLite'a taşı.
    fun load(range: String): JSONObject {
        val lines = synchronized(this) { lines() }
        // at sırası: cihazların kayıtları dosyada karışık.
        return shape(fold(lines).sortedBy { it.at }.map(::play), range, LocalDate.now())
    }

    private class Top(val song: String, val title: String, val artist: String) {
        var plays = 0
        var ms = 0L
        fun json() = JSONObject().put("song", song).put("title", title).put("artist", artist).put("plays", plays).put("ms", ms)
    }

    fun shape(all: List<Play>, range: String, today: LocalDate): JSONObject {
        fun month(d: LocalDate) = d.year * 12 + d.monthValue - 1
        fun days(d: LocalDate) = ChronoUnit.DAYS.between(d, today).coerceAtLeast(0)
        // Kaçıncı dönem geride: 0 bu dönem, 1 bir önceki.
        fun age(d: LocalDate): Int = when (range) {
            "week" -> (days(d) / 7).toInt()
            "month" -> (days(d) / 30).toInt()
            "year" -> (month(today) - month(d)).coerceAtLeast(0) / 12
            else -> 0
        }
        val now = all.filter { age(it.day) == 0 }
        val before = all.filter { age(it.day) == 1 }.sumOf { it.ms }
        val older = all.filter { age(it.day) > 0 }.mapTo(HashSet()) { it.song }

        val hours = LongArray(7 * 24)
        val by = LinkedHashMap<String, Top>()
        for (p in now) {
            hours[(p.day.dayOfWeek.value - 1) * 24 + p.hour] += p.ms
            val t = by.getOrPut(p.song) { Top(p.song, p.title, p.artist) }
            if (p.counted) t.plays++
            t.ms += p.ms
        }
        val songs = ranked(by.values)
        val artists = artists(songs)
        val (run, best) = streak(all, today)
        val first = all.minOfOrNull { it.day }
        return JSONObject()
            .put("empty", all.isEmpty())
            .put("since", first?.let(::longDate) ?: "")
            .put("ms", now.sumOf { it.ms })
            .put("before", before)
            .put("plays", now.count { it.counted })
            .put("songs", songs.size)
            .put("fresh", songs.count { it.song !in older })
            .put("artists", artists.size)
            .put("streak", run)
            .put("streakBest", best)
            .put("bars", bars(now, range, first ?: today, today))
            .put("topSongs", JSONArray(songs.take(10).map { it.json() }))
            .put("topArtists", JSONArray(artists.take(10).map { it.json() }))
            .put("hours", JSONArray(hours.toList()))
    }

    /** En çok dinlenen önce. */
    private fun ranked(v: Collection<Top>) = v.sortedWith(compareByDescending<Top> { it.plays }.thenByDescending { it.ms }.thenBy { it.title })

    /**
     * "A, B & C" ortak işi, tek başına da dinlenmiş her sanatçıya yazılır; hiçbiri öyle değilse
     * bütünü tek addır ("Simon & Garfunkel", "Tyler, The Creator").
     */
    private fun artists(songs: List<Top>): List<Top> {
        val known = songs.mapTo(HashSet()) { it.artist.trim() }
        val by = LinkedHashMap<String, Top>()
        for (s in songs) {
            val whole = s.artist.trim()
            if (whole.isEmpty()) continue
            val names = whole.split(", ", " & ", " ve ").map { it.trim() }.filter { it != whole && it in known }.distinct()
            for (n in names.ifEmpty { listOf(whole) }) {
                // Şarkılar çoktan aza: ilk gelen sanatçının en çok dinlenen şarkısı.
                val t = by.getOrPut(n) { Top(s.song, n, "") }
                t.plays += s.plays
                t.ms += s.ms
            }
        }
        return ranked(by.values)
    }

    /** (süren, en uzun). Bugün henüz bitmedi: dün dinlendiyse seri sürüyor. */
    private fun streak(all: List<Play>, today: LocalDate): Pair<Int, Int> {
        var run = 0
        var best = 0
        var prev: LocalDate? = null
        for (d in all.map { it.day }.distinct().sorted()) {
            run = if (prev == d.minusDays(1)) run + 1 else 1
            best = maxOf(best, run)
            prev = d
        }
        return (if (prev != null && prev >= today.minusDays(1)) run else 0) to best
    }

    /** Gün, ay ya da (uzun geçmişte) yıl başına bir çubuk; boş olanlar da durur. */
    private fun bars(now: List<Play>, range: String, first: LocalDate, today: LocalDate): JSONArray {
        fun ym(d: LocalDate) = d.year * 12L + d.monthValue - 1
        val t = today.toEpochDay()
        val (from, unit) = when {
            range == "week" -> t - 6 to 'd'
            range == "month" -> t - 29 to 'd'
            range == "year" -> ym(today) - 11 to 'm'
            t - first.toEpochDay() < 31 -> maxOf(first.toEpochDay(), t - 30) to 'd'
            ym(today) - ym(first) < 24 -> ym(first) to 'm'
            else -> first.year.toLong() to 'y'
        }
        fun slot(d: LocalDate) = when (unit) { 'd' -> d.toEpochDay(); 'm' -> ym(d); else -> d.year.toLong() }
        val sums = LongArray((slot(today) - from + 1).coerceAtLeast(1).toInt())
        for (p in now) (slot(p.day) - from).toInt().let { if (it in sums.indices) sums[it] += p.ms }
        return JSONArray(sums.mapIndexed { i, ms ->
            val k = from + i
            val (label, full) = when (unit) {
                'd' -> LocalDate.ofEpochDay(k).let { d -> (if (range == "week") SHORT_DAYS[d.dayOfWeek.value - 1] else "${d.dayOfMonth}") to longDate(d) }
                'm' -> MONTHS[(k % 12).toInt()].let { m -> m.take(3) to "$m ${k / 12}" }
                else -> "$k" to "$k"
            }
            JSONObject().put("label", label).put("full", full).put("ms", ms)
        })
    }

    private fun longDate(d: LocalDate) = "${d.dayOfMonth} ${MONTHS[d.monthValue - 1]} ${d.year}"
}
