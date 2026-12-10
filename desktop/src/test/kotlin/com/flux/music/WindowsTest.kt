package com.flux.music

import com.flux.music.desktop.Updater
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class WindowsTest {
    private fun zip(file: File, entries: Map<String, String>) {
        ZipOutputStream(file.outputStream()).use { z ->
            for ((name, text) in entries) { z.putNextEntry(ZipEntry(name)); z.write(text.toByteArray()); z.closeEntry() }
        }
    }

    @Test fun `var olan dosyanin ustune yazilir`() {
        val dir = kotlin.io.path.createTempDirectory("flux-mv").toFile()
        try {
            val dest = File(dir, "a.json").apply { writeText("eski") }
            val tmp = File(dir, "a.json.tmp").apply { writeText("yeni") }
            assertTrue(moveOver(tmp, dest))
            assertEquals("yeni", dest.readText())
            assertFalse(tmp.exists())
        } finally { dir.deleteRecursively() }
    }

    @Test fun `windows paketi update-new icine acilir`() {
        val dir = kotlin.io.path.createTempDirectory("flux-upd").toFile()
        try {
            val z = File(dir, "p.zip")
            // Üst klasör atılır; ters bölülü yollar da (PowerShell'in zip'i) kabul edilir.
            zip(z, mapOf("FluxMusic/FluxMusic.exe" to "exe", "FluxMusic/lib/core.jar" to "jar", "FluxMusic\\web\\index.html" to "html"))
            File(dir, "update-new/eski.txt").apply { parentFile.mkdirs(); writeText("x") }
            Updater.stage(z, dir)
            assertEquals("jar", File(dir, "update-new/lib/core.jar").readText())
            assertEquals("html", File(dir, "update-new/web/index.html").readText())
            assertFalse(File(dir, "update-new/eski.txt").exists())
        } finally { dir.deleteRecursively() }
    }

    @Test fun `paket disina yazan zip reddedilir`() {
        val dir = kotlin.io.path.createTempDirectory("flux-upd").toFile()
        try {
            val z = File(dir, "p.zip")
            zip(z, mapOf("FluxMusic/FluxMusic.exe" to "exe", "FluxMusic/lib/a.jar" to "jar", "FluxMusic/../../kacak.txt" to "x"))
            assertFailsWith<java.io.IOException> { Updater.stage(z, File(dir, "home").apply { mkdirs() }) }
            assertFalse(File(dir, "kacak.txt").exists())
        } finally { dir.deleteRecursively() }
    }
}
