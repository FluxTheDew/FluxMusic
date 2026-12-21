package com.flux.music

import java.io.File
import kotlin.io.path.createTempDirectory
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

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

    /** Güncelleme paketi kurulu klasörün üstüne açılınca eski jar kalmamalı, başlatıcılar çalıştırılabilir olmalı. */
    @Test
    fun updatePackageApplies() {
        val tar = File("build/distributions/FluxTube-Music-linux.tar.gz")
        if (!tar.isFile) return // distTar çalışmadıysa atla
        val dir = kotlin.io.path.createTempDirectory("flux-home").toFile()
        try {
            File(dir, "lib").mkdirs(); File(dir, "lib/old-0.1.1.jar").writeText("x")
            File(dir, "keep.txt").writeText("k")
            com.flux.music.desktop.Updater.stageLinux(tar, dir)
            assertTrue(File(dir, "lib/old-0.1.1.jar").exists()) // çalışırken dokunulmaz
            com.flux.music.desktop.Updater.applyStaged(dir)
            assertTrue(!File(dir, ".update").exists())
            assertTrue(!File(dir, "lib/old-0.1.1.jar").exists())
            assertTrue(File(dir, "lib").list()!!.any { it.startsWith("fluxtube-desktop") })
            assertTrue(File(dir, "bin/fluxtube-music").canExecute() && File(dir, "bin/fluxtube-desktop").canExecute())
            assertTrue(File(dir, "web/index.html").isFile && File(dir, "keep.txt").isFile)
            assertTrue(com.flux.music.desktop.Updater.newer("v0.1.12", "0.1.9") && !com.flux.music.desktop.Updater.newer("v0.1.12", "dev"))
        } finally {
            dir.deleteRecursively()
        }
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
}
