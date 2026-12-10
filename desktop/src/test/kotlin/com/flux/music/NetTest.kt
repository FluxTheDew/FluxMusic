package com.flux.music

import java.io.File
import kotlin.io.path.createTempDirectory
import kotlin.test.Test
import kotlin.test.assertTrue

/**
 * Ağa çıkan denemeler: sadece FLUX_NET=1 iken çalışır
 * (FLUX_NET=1 ./gradlew -p desktop test --tests '*NetTest*').
 */
class NetTest {
    private val on = System.getenv("FLUX_NET") == "1"

    private fun setup(): File {
        val dir = createTempDirectory("fluxnet").toFile()
        Platform.dataDir = dir
        Platform.log = { println(it) }
        Prefs.init()
        Library.init(dir)
        Sc.init()
        Yt.init()
        return dir
    }

    @Test
    fun soundcloudSearchAndStream() {
        if (!on) return
        setup()
        val songs = Sc.search("lofi hip hop")
        println("SC arama: ${songs.size} → ${songs.take(3).map { "${it.id} ${it.artist} - ${it.title}" }}")
        assertTrue(songs.isNotEmpty())
        println("SC client_id=" + org.schabi.newpipe.extractor.services.soundcloud.SoundcloudParsingHelper.clientId())
        val st = Sc.stream(songs.first().scId)
        println("SC akış: hls=${st.hls} suffix=${st.suffix} ${st.url.take(80)}")
        val code = Net.client.newCall(okhttp3.Request.Builder().url(st.url).header("Range", "bytes=0-1023").build()).execute().use { it.code }
        assertTrue(code == 200 || code == 206, "HTTP $code")
    }

    @Test
    fun soundcloudTrackPage() {
        if (!on) return
        setup()
        val t = Sc.track("187140363")
        println("SC parça: ${t.optString("title")} plays=${t.optLong("plays")} likes=${t.optLong("likes")} user=${t.getJSONObject("user")}")
        val w = Sc.waveform(t.optString("waveform"))
        println("SC dalga: ${w.length()} çubuk, ilk: ${w.optDouble(0)} max: ${(0 until w.length()).maxOf { w.optDouble(it) }}")
        assertTrue(w.length() == 180)
        val c = Sc.comments("187140363")
        println("SC yorum: ${c.length()} → ${if (c.length() > 0) c.getJSONObject(0) else "-"}")
        println("SC liste ara: ${Sc.searchJson("baris manco", "playlists").length()}, kişi: ${Sc.searchJson("baris manco", "artists").length()}")
        val uid = t.getJSONObject("user").optLong("id").toString()
        val a = Sc.artist(uid)
        println("SC sanatçı: ${a.optString("name")} parça=${a.getJSONArray("songs").length()} liste=${a.getJSONArray("lists").length()}")
        val h = Sc.home()
        println("SC ana sayfa: ${h.length()} bölüm → ${(0 until h.length()).map { h.getJSONObject(it).optString("title") + "(" + h.getJSONObject(it).getJSONArray("items").length() + ")" }}")
    }

    /** Türkiye'de engelli SC parçaları: Sc.Limited atılmalı ve YouTube'da doğru şarkı bulunmalı. */
    @Test
    fun soundcloudBlockedFallsBackToYoutube() {
        if (!on) return
        setup()
        for (q in listOf("mac demarco on the square", "tame impala the less i know the better", "daft punk veridis quo")) {
            val t = Sc.search(q, 10).firstOrNull() ?: continue
            val limited = try { Sc.stream(t.scId); false } catch (e: Sc.Limited) { true }
            if (!limited) { println("SC çalınabilir (engelsiz): ${t.artist} - ${t.title}"); continue }
            val vid = ScYt.videoFor(t)
            val a = Yt.audio(vid)
            println("SC engelli → YT: ${t.artist} - ${t.title} (${t.durationSec}s) → $vid ${a.suffix} ${a.bitrate / 1000} kbps")
            assertTrue(vid.isNotEmpty())
        }
    }

    /** Hesap verisinin kopyasıyla (FLUX_DATA) YT ana sayfa bölümleri. */
    @Test
    fun ytHomeWithAccount() {
        val d = System.getenv("FLUX_DATA") ?: return
        if (!on) return
        Platform.dataDir = File(d)
        Platform.log = { println(it) }
        Prefs.init(); Library.init(File(d)); Sc.init(); Yt.init(); YtAccount.init()
        println("YT giriş: ${YtAccount.loggedIn} varsayılan tarayıcı: " + com.flux.music.desktop.BrowserLogin.defaultBrowser())
        Platform.freshYtCookie = {
            com.flux.music.desktop.BrowserLogin.peek("youtube", "https://music.youtube.com/", listOf("youtube.com", "music.youtube.com")) { cs ->
                val yt = cs.filter { it.domain.trimStart('.').let { d -> d == "youtube.com" || d == "music.youtube.com" } }
                if (yt.none { it.name == "SAPISID" && it.value.isNotEmpty() }) null
                else yt.sortedBy { it.domain.length }.associateBy { it.name }.values.joinToString("; ") { "${it.name}=${it.value}" }
            }
        }
        val h = YtAccount.home()
        for (i in 0 until h.length()) {
            val o = h.getJSONObject(i)
            println("YT bölüm: " + (if (o.has("chips")) "chips(" + o.getJSONArray("chips").length() + ")" else o.optString("strap") + " / " + o.optString("title") + " (" + o.getJSONArray("items").length() + ") rows=" + o.optBoolean("rows")))
        }
        // Girişli ana sayfa: hesaba özel bölümler (girişsizde sadece 2-3 genel bölüm geliyor).
        assertTrue(h.length() > 5, "ana sayfa girişsiz gibi geldi")
    }

    /** Hesaba yazma: gizli deneme listesi oluştur → ekle → adını değiştir → çıkar → sil (YouTube). */
    @Test
    fun remotePlaylistRoundTrip() {
        val d = System.getenv("FLUX_DATA") ?: return
        if (!on || System.getenv("FLUX_WRITE") != "1") return
        Platform.dataDir = File(d)
        Prefs.init(); Library.init(File(d)); Sc.init(); Yt.init(); YtAccount.init()
        Platform.freshYtCookie = {
            com.flux.music.desktop.BrowserLogin.peek("youtube", "https://music.youtube.com/", listOf("youtube.com", "music.youtube.com")) { cs ->
                val yt = cs.filter { it.domain.trimStart('.').let { x -> x == "youtube.com" || x == "music.youtube.com" } }
                if (yt.none { it.name == "SAPISID" && it.value.isNotEmpty() }) null
                else yt.sortedBy { it.domain.length }.associateBy { it.name }.values.joinToString("; ") { "${it.name}=${it.value}" }
            }
        }
        YtAccount.refreshCookie()
        val yid = YtAccount.createPlaylist("FluxTest silinecek", listOf("B4QmMK9Qpws"))
        println("YT liste: $yid")
        YtAccount.addToPlaylist(yid, listOf("PvM79DJ2PmM"))
        YtAccount.renamePlaylist(yid, "FluxTest 2")
        Thread.sleep(1500) // eklenenler listede hemen görünmeyebiliyor
        YtAccount.removeFromPlaylist(yid, "B4QmMK9Qpws")
        val left = YtAccount.playlistSongs(yid).map { it.videoId }
        println("YT kalan: $left")
        YtAccount.deletePlaylist(yid)
        assertTrue(left == listOf("PvM79DJ2PmM"))
    }
}
