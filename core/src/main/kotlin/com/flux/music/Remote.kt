package com.flux.music

import kotlin.concurrent.thread

/**
 * Uygulamada yapılan beğeni ve liste değişikliklerini anında hesaba (YouTube Music / SoundCloud)
 * yazar; böylece music.youtube.com ya da soundcloud.com açılınca aynısı görünür. Yerel değişiklik
 * hemen yapılır, hesaba yazma arka planda; hata olursa kayıt defterine düşer, arayüz beklemez.
 */
object Remote {
    private fun bg(what: String, work: () -> Unit) {
        if (!Net.online()) { Logbook.add("ERR", "$what: çevrimdışı, hesaba yazılamadı"); return }
        thread(isDaemon = true, name = "remote") {
            try { work() } catch (e: Exception) { Logbook.add("ERR", "$what: ${e.message}") }
        }
    }

    /**
     * SoundCloud liste yazma uçları (oluştur / düzenle / sil) uygulama dışından gelen isteklere
     * bot doğrulaması (captcha) gösteriyor; onu aşmaya çalışmıyoruz. Beğeni ve takip çalışıyor.
     * SC listeleri bu yüzden sadece uygulamada değişir; bunu bir kez kayıt defterine yaz.
     */
    @Volatile private var scListNoted = false
    private fun scListsLocalOnly() {
        if (scListNoted) return
        scListNoted = true
        Logbook.add("SYS", "SoundCloud listeleri sadece uygulamada değişir: SoundCloud liste düzenlemeyi uygulama dışından engelliyor (beğeniler hesaba yazılıyor)")
    }

    private val Song.ytOk get() = isYt && YtAccount.loggedIn
    private val Song.scOk get() = isSc && Sc.loggedIn

    fun like(id: String, on: Boolean) {
        val s = Library.get(id) ?: return
        when {
            s.ytOk -> bg("YouTube beğeni") { YtAccount.rate(s.videoId, on) }
            s.scOk -> bg("SoundCloud beğeni") { Sc.like(s.scId, on) }
        }
    }

    /** Hesaptaki karşılığı: ("yt"|"sc", liste kimliği) ya da null (sadece bu uygulamada). */
    private fun target(pid: String): Pair<String, String>? {
        val src = Library.playlist(pid)?.src ?: return null
        return when {
            src.startsWith("sc:") && Sc.loggedIn -> "sc" to src.removePrefix("sc:")
            src.startsWith("yt:") && YtAccount.loggedIn -> "yt" to src.removePrefix("yt:")
            else -> null
        }
    }

    /** Yeni liste: o anki moda göre (SC modunda SoundCloud'da, yoksa YouTube'da) oluştur ve bağla. */
    fun created(pid: String, mode: String) {
        val p = Library.playlist(pid) ?: return
        val songs = p.songs.mapNotNull { Library.get(it) }
        if (mode == "sc") scListsLocalOnly()
        else if (mode != "sc" && YtAccount.loggedIn) bg("YouTube listesi") {
            val id = YtAccount.createPlaylist(p.name, songs.filter { it.isYt }.map { it.videoId })
            Library.editPlaylist(pid) { it.copy(src = "yt:$id") }
            Logbook.add("SYS", "“${p.name}” YouTube Music'te de oluşturuldu")
        }
    }

    /** Ekleme / çıkarma / taşıma sonrası. SoundCloud: sıranın tamamı; YouTube: eklenen / çıkan. */
    fun added(pid: String, ids: List<String>) {
        val (kind, rid) = target(pid) ?: return
        if (kind == "sc") resyncSc(pid, rid)
        else if (rid == "LM") ids.forEach { like(it, true) }
        else {
            val vids = ids.mapNotNull { Library.get(it) }.filter { it.isYt }.map { it.videoId }
            if (vids.isNotEmpty()) bg("YouTube listesine ekleme") { YtAccount.addToPlaylist(rid, vids) }
        }
    }

    fun removed(pid: String, id: String) {
        val (kind, rid) = target(pid) ?: return
        if (kind == "sc") resyncSc(pid, rid)
        else if (rid == "LM") like(id, false)
        else Library.get(id)?.takeIf { it.isYt }?.let { s -> bg("YouTube listesinden çıkarma") { YtAccount.removeFromPlaylist(rid, s.videoId) } }
    }

    fun moved(pid: String) {
        val (kind, rid) = target(pid) ?: return
        if (kind == "sc") resyncSc(pid, rid) // YouTube'da sıra değişikliği şimdilik yazılmıyor
    }

    @Suppress("UNUSED_PARAMETER")
    private fun resyncSc(pid: String, rid: String) = scListsLocalOnly()

    fun renamed(pid: String, name: String) {
        val (kind, rid) = target(pid) ?: return
        if (rid == "LM") return
        if (kind == "sc") scListsLocalOnly() else bg("liste adı") { YtAccount.renamePlaylist(rid, name) }
    }

    /** Silmeden ÖNCE çağır (kaynak bilgisi lazım). Sadece kendi oluşturduğun listeler silinir. */
    fun deleting(pid: String) {
        val (kind, rid) = target(pid) ?: return
        if (rid == "LM") return
        if (kind == "sc") scListsLocalOnly() else bg("liste silme") { YtAccount.deletePlaylist(rid) }
    }
}
