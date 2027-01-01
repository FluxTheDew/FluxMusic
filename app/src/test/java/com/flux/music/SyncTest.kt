package com.flux.music

import org.junit.Assume.assumeTrue
import java.io.File
import java.net.InetAddress
import java.net.InetSocketAddress
import kotlin.io.path.createTempDirectory
import kotlin.test.Test
import kotlin.test.assertEquals

/** Telefonun eşitlemesi gerçek bilgisayar uygulamasıyla konuşuyor mu. CI verir: FLUX_NATIVE=…/flux-music */
class SyncTest {
    private val pc = createTempDirectory("fmpc").toFile()
    private val at = InetSocketAddress(InetAddress.getByName("127.0.0.1"), 47911)

    private fun sql(q: String): String {
        val p = ProcessBuilder("sqlite3", "-cmd", ".timeout 5000", "$pc/stats.db", q).redirectErrorStream(true).start()
        return p.inputStream.bufferedReader().readText().trim().also { p.waitFor() }
    }

    private fun wait(what: String, secs: Int = 15, ok: () -> Boolean) {
        for (i in 0 until secs * 10) { if (ok()) return; Thread.sleep(100) }
        error("$what olmadı: telefon ${Sync.json()} · pc ${sql("SELECT * FROM pair; SELECT id, addr, live, status FROM peers; SELECT * FROM near")}")
    }

    private fun pairState() = Sync.json().optJSONObject("pair")?.let { it.getString("state") to it.getString("code") }

    /** Kod iki ekranda aynı; ikisi de onaylayınca biter. */
    private fun approve() {
        wait("kod") { pairState()?.first == "code" && sql("SELECT state FROM pair") == "code" }
        assertEquals(sql("SELECT code FROM pair"), pairState()!!.second)
        Sync.answer(true)
        Thread.sleep(500)
        assertEquals("0", sql("SELECT count(*) FROM peers"))
        sql("UPDATE pair SET state = 'yes'")
        wait("eşleşme") { pairState()?.first == "done" && sql("SELECT state FROM pair") == "done" }
        Sync.answer(false)
        wait("bağlantı", 40) { Sync.json().getJSONArray("peers").getJSONObject(0).getBoolean("live") && sql("SELECT live FROM peers") == "1" }
    }

    private fun phone() = Stats.rowsAfter(emptyMap()).map { "${it.dev}|${it.rev}|${it.at}|${it.ms}|${if (it.counted) 1 else 0}|${it.title}" }.sorted()
    private fun desktop() = sql("SELECT dev, rev, at, ms, counted, title FROM plays").lines().filter { it.isNotEmpty() }.sorted()
    private fun same(what: String, n: Int) = wait(what, 40) { phone().let { it.size == n && it == desktop() } }

    private fun playOnPc(id: String, at: Long) {
        sql("INSERT INTO seen SELECT value, 1 FROM meta WHERE key = 'dev' ON CONFLICT(dev) DO UPDATE SET rev = rev + 1;" +
            "INSERT INTO plays(song, title, artist, at, ms, counted, dev, rev) SELECT '$id', 'Gönül \"ş\" İ/ı', 'a', $at, 40000, 1, dev, rev FROM seen WHERE dev = '$pcId'")
    }

    private val pcId by lazy { sql("SELECT value FROM meta WHERE key = 'dev'") }

    @Test
    fun phoneAndComputerAgree() {
        val exe = System.getenv("FLUX_NATIVE")
        assumeTrue(exe != null)
        File(pc, "account.json").writeText("""{"cookie": "SAPISID=x; SID=y", "handle": "@deneme"}""")
        val dir = createTempDirectory("fmtel").toFile()
        Platform.dataDir = dir
        Platform.store = { name -> FileStore(File(dir, "$name.json")) }
        Platform.store("account").apply { put("cookie", "SAPISID=q; SID=z"); put("handle", "@deneme") }
        Prefs.init()
        Library.init(dir)
        YtAccount.init()
        Sync.port = 47912
        Sync.init(dir)
        // Bilgisayarda uygulama açıkmış gibi.
        val ui = ProcessBuilder("flock", "$pc/ui.lock", "sleep", "300").start()
        val app = ProcessBuilder(exe, "--sync", "--data", "$pc").apply { environment()["FLUX_SYNC_PORT"] = "47911" }.inheritIO().start()
        try {
            wait("açılış") { sql("SELECT count(*) FROM meta") == "2" }
            Sync.open = true
            Sync.start()
            val now = System.currentTimeMillis()
            for (i in 0 until 700) Stats.merge(listOf(Stats.Row("eski", i + 1L, now - 9_000_000 + i, 60_000, true, "yt:$i", "ş$i", "a")))
            playOnPc("yt:pc1", now - 50)

            wait("bulma") { Sync.greet(at); Sync.json().getJSONArray("near").length() == 1 }
            Sync.ask(pcId)
            approve()
            same("ilk birleşme", 701)
            playOnPc("yt:pc2", now - 40)
            same("pc → telefon", 702)
            var clock = 1000L
            for (i in 0..36) { Stats.tick("x:tel", 1, true, i * 1000L, 200_000, clock); clock += 1000 }
            same("telefon → pc, sayılınca (35. saniyede yazılır)", 703)
            Stats.finish()
            same("telefon → pc, bitince", 703)
            assertEquals("36000", sql("SELECT ms FROM plays WHERE song = 'x:tel'"))

            // Kaldır, bu kez bilgisayardan eşleştir.
            Sync.forget(pcId)
            sql("DELETE FROM peers")
            wait("bulma") { Sync.greet(at); sql("SELECT count(*) FROM near WHERE id = '${Stats.device}'") == "1" }
            sql("INSERT OR REPLACE INTO pair SELECT 1, id, name, '', 'ask' FROM near")
            approve()
            Stats.clear()
            same("silme", 0)

            // Hesap değişince kesilir.
            File(pc, "account.json").writeText("""{"cookie": "SAPISID=x; SID=y", "handle": "@baska"}""")
            wait("kopma") { !Sync.json().getJSONArray("peers").getJSONObject(0).getBoolean("live") }
            playOnPc("yt:gizli", System.currentTimeMillis())
            Thread.sleep(4000)
            assertEquals(0, phone().size)
        } finally {
            Sync.stop()
            app.destroyForcibly()
            ui.destroyForcibly()
        }
    }
}
