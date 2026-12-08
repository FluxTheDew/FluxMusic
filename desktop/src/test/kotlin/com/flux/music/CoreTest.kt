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
}
