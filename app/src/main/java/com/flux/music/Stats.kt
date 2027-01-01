package com.flux.music

import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.temporal.ChronoUnit

/**
 * Dinleme istatistikleri: neyi, ne zaman, ne kadar dinledin. Kurallar bilgisayardakiyle aynı
 * (native/src/stats.rs); birini değiştirince ötekini de değiştir.
 *
 * Her dinleme plays.jsonl'de bir satır. Süren dinleme plays.open'da durur, bitince dosyaya eklenir:
 * uygulama öldürülürse en çok son 10 saniyesi kaybolur.
 */
object Stats {
    /** Bundan kısası şarkı atlarken geçilmiştir, hiç yazılmaz. */
    private const val LEAST = 5_000L
    /** Bu kadar ya da şarkının yarısı duyulduysa "bir kez dinlendi" sayılır. */
    private const val PLAYED = 30_000L

    val MONTHS = listOf("Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık")
    private val SHORT_DAYS = listOf("Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz")

    private class Open(val song: String, var turn: Int, val at: Long, var dur: Long) {
        var ms = 0L
        var saved = 0L
    }

    private lateinit var file: File
    private lateinit var openFile: File
    private var cur: Open? = null
    private var last = 0L

    @Synchronized
    fun init(dir: File) {
        file = File(dir, "plays.jsonl")
        openFile = File(dir, "plays.open")
        cur = null
        last = 0
        // Yarım yazılmış satır sonrakiyle birleşmesin.
        runCatching { if (file.exists() && file.length() > 0 && !file.readText().endsWith("\n")) file.appendText("\n") }
        closeOpenFile()
    }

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
        if (o.ms >= LEAST && (o.saved == 0L || o.ms - o.saved >= 10_000)) save(o)
    }

    /** Süren dinlemeyi kapat. */
    @Synchronized
    fun finish() {
        val o = cur ?: return
        cur = null
        if (o.ms < LEAST) return
        save(o)
        closeOpenFile()
    }

    private fun save(o: Open) {
        val s = Library.get(o.song)
        o.saved = o.ms
        val line = JSONObject().put("song", o.song).put("title", s?.title ?: "").put("artist", s?.artist ?: "")
            .put("at", o.at).put("ms", o.ms).put("counted", o.ms >= PLAYED || o.dur > 0 && o.ms * 2 >= o.dur)
        write { openFile.writeText(line.toString()) }
    }

    private fun closeOpenFile() = write {
        if (!openFile.exists()) return@write
        val line = openFile.readText()
        if (parse(line) != null) file.appendText(line + "\n")
        openFile.delete()
    }

    private fun write(work: () -> Unit) {
        runCatching(work).onFailure { Logbook.add("ERR", "istatistik yazılamadı: ${it.message}") }
    }

    /** Bütün geçmişi sil. */
    @Synchronized
    fun clear() {
        cur = null
        openFile.delete()
        if (file.exists() && !file.delete()) error("istatistik dosyası silinemedi")
    }

    // --- sayfa ---------------------------------------------------------------------------------

    class Play(val song: String, val title: String, val artist: String, val ms: Long, val counted: Boolean, val day: LocalDate, val hour: Int)

    private fun parse(line: String): Play? = runCatching {
        val o = JSONObject(line)
        val t = Instant.ofEpochMilli(o.getLong("at")).atZone(ZoneId.systemDefault())
        Play(o.getString("song"), o.optString("title"), o.optString("artist"), o.getLong("ms"), o.optBoolean("counted"), t.toLocalDate(), t.hour)
    }.getOrNull()

    /** [range]: week | month | year | all */
    // shortcut: her açılışta bütün dosya okunur; yüz binlerce dinlemede yavaşlarsa SQLite'a taşı.
    fun load(range: String): JSONObject {
        val lines = synchronized(this) {
            (if (file.exists()) file.readLines() else emptyList()) + (if (openFile.exists()) openFile.readLines() else emptyList())
        }
        return shape(lines.mapNotNull(::parse), range, LocalDate.now())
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
