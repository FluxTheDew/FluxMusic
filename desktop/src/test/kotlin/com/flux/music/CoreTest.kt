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
}
