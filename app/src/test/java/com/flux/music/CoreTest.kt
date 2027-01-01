package com.flux.music

import java.io.File
import kotlin.io.path.createTempDirectory
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertNull

class CoreTest {
    @Test
    fun sameSongDifferentUploadsShareKey() {
        val a = Suggestions.songKey("Kara Sevda (Official Video)", "Cem Karaca")
        val b = Suggestions.songKey("Kara Sevda", "Cem Karaca, Apaşlar")
        assertEquals(a, b)
        assertNotEquals(a, Suggestions.songKey("Islak Islak", "Cem Karaca"))
        val tokyo = Suggestions.songKey("tokyo", "Niko Rubio")
        assertEquals(tokyo, Suggestions.songKey("Niko Rubio - tokyo (Official Music Video)", "Niko Rubio"))
        assertEquals(tokyo, Suggestions.songKey("Niko Rubio - tokyo", "NikoRubioVEVO"))
        assertNotEquals(tokyo, Suggestions.songKey("Niko Rubio - late night swim", "Niko Rubio"))
    }

    @Test
    fun fileStoreSurvivesReload() {
        val f = File(createTempDirectory().toFile(), "prefs.json")
        FileStore(f).apply { put("radio", "true"); put("tap", "now"); put("tap", null) }
        val again = FileStore(f)
        assertEquals("true", again.get("radio"))
        assertNull(again.get("tap"))
        again.clear()
        assertNull(FileStore(f).get("radio"))
    }

    @Test
    fun youtubeCookieDropsStTokens() {
        val big = (1..40).joinToString("; ") { "ST-abc$it=" + "x".repeat(900) }
        val raw = "SID=s1; SAPISID=a/b; $big; __Secure-3PAPISID=c; SID=dupe; LOGIN_INFO=li"
        val slim = YtAccount.slimCookie(raw)
        assertEquals("SID=s1; SAPISID=a/b; __Secure-3PAPISID=c; LOGIN_INFO=li", slim)
        assert(raw.length > 36000 && slim.length < 100)
    }

    @Test
    fun libraryRevOnlyMovesOnRealChanges() {
        val dir = createTempDirectory("fmlib").toFile()
        Platform.dataDir = dir
        Prefs.init()
        Library.init(dir)
        val s = Song(id = "local:/x/a.mp3", title = "A", artist = "B", durationSec = 10, thumb = "", file = "/x/a.mp3")
        Library.upsertAll(listOf(s))
        val r0 = Library.rev
        // Kitaplıkta zaten aynısı var (ör. sıraya eklendi): arayüz yenilenmesin.
        Library.upsertAll(listOf(Library.get(s.id)!!))
        assertEquals(r0, Library.rev)
        // Çalınma: sayfalar yenilenmez, sadece playRev ilerler.
        val p0 = Library.playRev
        Library.markPlayed(s.id)
        assertEquals(r0, Library.rev)
        assertEquals(p0 + 1, Library.playRev)
        assertEquals(1, Library.get(s.id)!!.plays)
        // Gerçek değişiklik: rev ilerler.
        Library.upsertAll(listOf(s.copy(title = "A2")))
        assertEquals(r0 + 1, Library.rev)
    }

    @Test
    fun statsWindowsTopsStreaksAndHours() {
        val today = java.time.LocalDate.of(2026, 12, 31) // Perşembe
        fun play(song: String, artist: String, ago: Long, hour: Int, secs: Long) =
            Stats.Play(song, song, artist, secs * 1000, secs >= 30, today.minusDays(ago), hour)
        val all = listOf(
            play("eski", "A", 40, 9, 200), play("a", "A", 8, 9, 100), play("a", "A", 2, 9, 200),
            play("b", "B", 1, 23, 200), play("c", "A, B", 0, 23, 200), play("d", "Simon & Garfunkel", 0, 23, 10),
        )
        // Bilgisayardaki testle (stats.rs) aynı sayılar çıkmalı.
        val w = Stats.shape(all, "week", today)
        assertEquals(listOf(610_000L, 100_000L, 3L, 4L, 3L), listOf("ms", "before", "plays", "songs", "fresh").map(w::getLong))
        assertEquals(listOf(3, 3), listOf(w.getInt("streak"), w.getInt("streakBest")))
        assertEquals(210_000L, w.getJSONArray("hours").getLong(3 * 24 + 23))
        val bar = w.getJSONArray("bars").getJSONObject(6)
        assertEquals("Per" to 210_000L, bar.getString("label") to bar.getLong("ms"))
        val artists = w.getJSONArray("topArtists")
        assertEquals(listOf(3, 2, 2), listOf(artists.length(), artists.getJSONObject(0).getInt("plays"), artists.getJSONObject(1).getInt("plays")))
        assertEquals("Simon & Garfunkel", artists.getJSONObject(2).getString("title"))
        val y = Stats.shape(all, "year", today).getJSONArray("bars")
        assertEquals(12 to "Aralık 2026", y.length() to y.getJSONObject(11).getString("full"))
        assertEquals(2, Stats.shape(all, "all", today).getJSONArray("bars").length())
        assertEquals(0, Stats.shape(all, "all", today.plusDays(5)).getInt("streak"))
    }

    @Test
    fun statsCountOnlyHeardTime() {
        val dir = createTempDirectory("fmstats").toFile()
        Platform.dataDir = dir
        Prefs.init()
        Library.init(dir)
        Stats.init(dir, "ben")
        var clock = 1000L
        fun second(turn: Int, playing: Boolean, pos: Long, gone: Long = 1000) { clock += gone; Stats.tick("x:1", turn, playing, pos, 100_000, clock) }
        for (i in 0 until 41) second(1, i % 2 == 0, i * 500L)
        second(2, true, 20_000, 9_000_000) // kopan bağlantı aynı dinleme; uyku en çok 2 sn sayılır
        second(3, true, 0) // baştan: yeni dinleme, 5 sn'den kısa kalır
        Stats.finish()
        val s = Stats.load("week")
        assertEquals(listOf(22_000L, 0L, 1L), listOf("ms", "plays", "songs").map(s::getLong))
        // Uygulama öldürülürse yarım kalan dinleme sonraki açılışta yerine konur.
        for (i in 0 until 12) second(4, true, i * 1000L)
        Stats.init(dir, "ben")
        assertEquals(listOf(22_000L, 10_000L), Stats.rowsAfter(emptyMap()).sortedBy { it.rev }.map { it.ms / 1000 * 1000 }.let { listOf(it[0], it[1]) })
        Stats.clear()
        assertEquals(true, Stats.load("all").getBoolean("empty"))
    }

    @Test
    fun mergingTwiceOrOutOfDateChangesNothing() {
        val dir = createTempDirectory("fmmerge").toFile()
        Platform.dataDir = dir
        Prefs.init()
        Library.init(dir)
        Stats.init(dir, "ben")
        fun row(rev: Long, at: Long, ms: Long) = Stats.Row("öteki", rev, at, ms, true, "x:1", "ş", "a")
        fun got() = Stats.rowsAfter(emptyMap()).sortedBy { it.at }.map { it.at to it.ms }
        // Bilgisayardaki testle (stats.rs) aynı adımlar.
        assertEquals(true, Stats.merge(listOf(row(1, 1000, 30_000), row(2, 2000, 5_000), row(3, 1000, 90_000))))
        assertEquals(false, Stats.merge(listOf(row(1, 1000, 30_000), row(3, 1000, 1))))
        assertEquals(listOf(1000L to 90_000L, 2000L to 5_000L), got())
        assertEquals(listOf(true, false), listOf(Stats.clearUntil(1500), Stats.clearUntil(1500)))
        assertEquals(true, Stats.merge(listOf(row(4, 1200, 7_000), row(5, 3000, 8_000), row(6, -5, 1))))
        val want = listOf(2000L to 5_000L, 3000L to 8_000L)
        assertEquals(want, got())
        // Yarım satırla kapanmış dosya ve yeniden açılış.
        File(dir, "plays.jsonl").appendText("{\"dev\":\"ya")
        Stats.init(dir, "ben")
        assertEquals(want to 5L, got() to Stats.have()["öteki"])
        assertEquals(1500L, Stats.cleared)
    }
}
