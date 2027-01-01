package com.flux.music

import android.app.PendingIntent
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException

/**
 * Çalma servisi: ExoPlayer + MediaSession (bildirim, kilit ekranı, kulaklık tuşları).
 *
 * Sıra = oynatıcının listesi. Her değişiklikte queue.json'a yazılır; servis
 * yeniden açıldığında aynı sıra, aynı şarkı ve aynı saniyeden devam eder.
 *
 * YouTube şarkılarının adresi "ytm:<videoId>". Gerçek adres çalınacağı an
 * çözülür: indirilmişse dosya, değilse YouTube akışı. Böylece sıradayken
 * indirilen şarkı otomatik olarak dosyadan çalar.
 */
@OptIn(UnstableApi::class)
class PlaybackService : MediaSessionService() {

    private lateinit var player: ExoPlayer
    private lateinit var session: MediaSession
    private lateinit var queueFile: File
    private val handler = Handler(Looper.getMainLooper())
    private var errorsInRow = 0
    private var retried = HashSet<String>()
    /** Her yeni çalmada artar: istatistik aynı şarkının tekrarını ayrı saysın. */
    private var turn = 0

    override fun onCreate() {
        super.onCreate()
        instance = this
        queueFile = File(filesDir, "queue.json")

        val http = OkHttpDataSource.Factory(Net.client)
            .setUserAgent(Net.UA)
            .setDefaultRequestProperties(Net.streamHeaders)
        val upstream = DefaultDataSource.Factory(this, http)
        val resolving = ResolvingDataSource.Factory(upstream) { spec -> resolve(spec) }

        player = ExoPlayer.Builder(this)
            .setMediaSourceFactory(DefaultMediaSourceFactory(resolving))
            .setAudioAttributes(
                AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(),
                true,
            )
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        player.addListener(listener)

        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        // Medya bildirimi (ve onu kullanan widget'lar, ör. Nothing OS) Media3'ün ▶ ikonunu değil uygulama ikonunu göstersin.
        setMediaNotificationProvider(
            androidx.media3.session.DefaultMediaNotificationProvider.Builder(this).build()
                .apply { setSmallIcon(R.drawable.ic_stat) }
        )
        session = MediaSession.Builder(this, RadioPlayer(player, { suggestions.canSkip() }, { suggestions.skip() }))
            .setCallback(callback)
            .setSessionActivity(open)
            .build()

        restore()
        handler.postDelayed(autosave, 10_000)
        handler.postDelayed(nearEnd, 1000)
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession = session

    override fun onTaskRemoved(rootIntent: Intent?) {
        save()
        if (!player.playWhenReady || player.mediaItemCount == 0) stopSelf()
    }

    override fun onDestroy() {
        handler.removeCallbacks(autosave)
        handler.removeCallbacks(nearEnd)
        if (instance === this) instance = null
        save()
        Stats.finish()
        session.release()
        player.release()
        super.onDestroy()
    }

    // --- adres çözme ------------------------------------------------------------

    /** Yükleme iş parçacığında çalışır; ağ çağrısı yapabilir. */
    private fun resolve(spec: DataSpec): DataSpec {
        val u = spec.uri
        if (u.scheme == "sch") {
            // HLS olarak kurulmuş SoundCloud öğesi: akış listesinin adresi. Değilse öğe "scm:" ile yeniden kurulur.
            val id = "sc:" + u.schemeSpecificPart
            if (Library.get(id)?.file?.let { File(it).exists() } == true) { ScHls.notHls.add(id); throw ScHls.NotHls("indirilmiş") }
            if (!Net.online()) throw IOException("çevrimdışı ve indirilmemiş")
            val st = try { Sc.stream(u.schemeSpecificPart) } catch (e: Sc.Limited) { null }
            if (st == null || !st.hls) { ScHls.notHls.add(id); throw ScHls.NotHls("HLS değil") }
            return spec.withUri(Uri.parse(st.url))
        }
        if (u.scheme != "ytm" && u.scheme != "scm") return spec
        val sc = u.scheme == "scm"
        val song = Library.get((if (sc) "sc:" else "yt:") + u.schemeSpecificPart)
        song?.file?.let { f -> File(f).takeIf { it.exists() }?.let { return spec.withUri(Uri.fromFile(it)) } }
        if (!Net.online()) throw IOException("çevrimdışı ve indirilmemiş")
        if (!sc) return spec.withUri(Uri.parse(Yt.audio(u.schemeSpecificPart).url))
        // SoundCloud: tam ve düz (HLS olmayan) akış varsa o; yoksa aynı şarkı YouTube'dan.
        val st = try { Sc.stream(u.schemeSpecificPart).takeIf { !it.hls } } catch (e: Sc.Limited) { null }
        if (st != null) return spec.withUri(Uri.parse(st.url))
        val s = song ?: throw IOException("parça kitaplıkta yok")
        Logbook.add("SYS", "${s.title}: SoundCloud'da tam akış yok, YouTube'dan çalınıyor")
        return spec.withUri(Uri.parse(Yt.audio(ScYt.videoFor(s)).url))
    }

    // --- olaylar ----------------------------------------------------------------

    private val listener = object : Player.Listener {
        override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
            turn++
            mediaItem?.mediaId?.let { Library.markPlayed(it) }
            save()
            suggestions.onQueueChanged()
        }

        override fun onTimelineChanged(timeline: Timeline, reason: Int) {
            if (reason == Player.TIMELINE_CHANGE_REASON_PLAYLIST_CHANGED) {
                save()
                suggestions.onQueueChanged()
            }
        }

        override fun onPlaybackStateChanged(state: Int) {
            if (state == Player.STATE_ENDED) suggestions.onQueueChanged()
        }

        override fun onRepeatModeChanged(repeatMode: Int) {
            suggestions.onQueueChanged()
        }

        override fun onIsPlayingChanged(isPlaying: Boolean) {
            if (isPlaying) { errorsInRow = 0; retried.clear() } else save()
        }

        override fun onPlayerError(error: PlaybackException) {
            val item = player.currentMediaItem
            val id = item?.mediaId ?: ""
            val song = Library.get(id)
            // SoundCloud parçası HLS değilmiş: düz akış / YouTube yolu ile yeniden kur, kaldığı yerden sürdür.
            if (song != null && generateSequence<Throwable>(error) { it.cause }.any { it is ScHls.NotHls } && id in ScHls.notHls) {
                val pos = player.currentPosition
                player.replaceMediaItem(player.currentMediaItemIndex, song.mediaItem())
                player.seekTo(player.currentMediaItemIndex, pos)
                player.prepare()
                return
            }
            Logbook.add("ERR", "${song?.title ?: id}: ${error.cause?.message ?: error.errorCodeName}")
            // Kullanıcı çalmak istemiyorsa (ör. açılışta geri yükleme) kendi kendine ilerleme.
            if (!player.playWhenReady) return

            // Süresi dolmuş YouTube adresi olabilir: bir kez taze adresle dene.
            if (song?.isRemote == true && !song.offline && Net.online() && retried.add(id)) {
                Yt.forget(song.videoId)
                player.prepare()
                return
            }
            // Çalınamayanı atla, sıradakine geç (çevrimdışıyken indirilmemişler).
            errorsInRow++
            if (errorsInRow < player.mediaItemCount && player.hasNextMediaItem() && Prefs.skipOffline) {
                player.seekToNextMediaItem()
                player.prepare()
                player.play()
            } else {
                errorsInRow = 0
            }
        }
    }

    // --- öneriler: ortak motor (core/Suggestions) -----------------------------------------

    val suggestions = Suggestions(object : QueueHost {
        override fun ids() = (0 until player.mediaItemCount).map { player.getMediaItemAt(it).mediaId }
        override fun currentId() = player.currentMediaItem?.mediaId
        override fun hasNext() = player.hasNextMediaItem()
        override fun repeatOff() = player.repeatMode == Player.REPEAT_MODE_OFF
        override fun ended() = player.playbackState == Player.STATE_ENDED
        override fun append(song: Song, startNow: Boolean) {
            player.addMediaItem(song.mediaItem())
            if (startNow) {
                player.seekToNextMediaItem()
                player.prepare()
                player.play()
            }
        }
        override fun post(block: () -> Unit) { handler.post(block) }
    })

    /** Saniyede bir: dinlenen süreyi say, son şarkının sonuna doğru sıradaki öneriyi koy. */
    private val nearEnd = object : Runnable {
        override fun run() {
            handler.postDelayed(this, 1000)
            Stats.tick(player.currentMediaItem?.mediaId, turn, player.isPlaying, player.currentPosition, player.duration, SystemClock.elapsedRealtime())
            suggestions.nearEnd(player.isPlaying, player.duration, player.currentPosition)
        }
    }

    private val autosave = object : Runnable {
        override fun run() {
            if (player.isPlaying) save()
            handler.postDelayed(this, 10_000)
        }
    }

    // --- denetleyiciden gelen şarkılar -------------------------------------------

    /**
     * Denetleyiciden (arayüz, bildirim) gelen öğelerin adresi güvenlik gereği
     * düşürülüyor; kimlikten kitaplıktaki tam hali yeniden kuruluyor.
     */
    private val callback = object : MediaSession.Callback {
        override fun onAddMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: MutableList<MediaItem>,
        ): ListenableFuture<MutableList<MediaItem>> {
            val out = mediaItems.mapNotNull { mediaItemOf(it.mediaId) }.toMutableList()
            return Futures.immediateFuture(out)
        }
    }

    // --- sırayı sakla / geri yükle --------------------------------------------------

    private fun save() {
        val ids = JSONArray()
        for (i in 0 until player.mediaItemCount) ids.put(player.getMediaItemAt(i).mediaId)
        val o = JSONObject()
            .put("ids", ids)
            .put("index", player.currentMediaItemIndex)
            .put("pos", player.currentPosition.coerceAtLeast(0))
            .put("repeat", player.repeatMode)
        runCatching {
            val tmp = File(filesDir, "queue.json.tmp")
            tmp.writeText(o.toString())
            tmp.renameTo(queueFile)
        }
    }

    private fun restore() {
        if (!queueFile.exists()) return
        try {
            val o = JSONObject(queueFile.readText())
            val ids = o.optJSONArray("ids") ?: return
            var index = o.optInt("index", 0)
            val items = ArrayList<MediaItem>()
            for (i in 0 until ids.length()) {
                val item = mediaItemOf(ids.getString(i))
                if (item == null) { if (i < index) index--; continue }
                items.add(item)
            }
            if (items.isEmpty()) return
            index = index.coerceIn(0, items.size - 1)
            player.setMediaItems(items, index, o.optLong("pos", 0))
            player.repeatMode = o.optInt("repeat", Player.REPEAT_MODE_OFF)
            player.prepare()
            Logbook.add("SYS", "sıra geri yüklendi: ${items.size} şarkı")
        } catch (e: Exception) {
            Logbook.add("ERR", "sıra okunamadı: ${e.message}")
        }
    }

    companion object {
        @Volatile var instance: PlaybackService? = null
    }
}
