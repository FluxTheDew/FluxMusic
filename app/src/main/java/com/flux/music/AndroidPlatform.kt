package com.flux.music

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.util.Log
import android.webkit.CookieManager
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata

/*
 * Ortak çekirdeği (core/) Android'e bağlayan parçalar: ayar kaydı, ağ durumu,
 * indirme servisi ve şarkı → MediaItem.
 */
object AndroidPlatform {
    fun init(ctx: Context) {
        val app = ctx.applicationContext
        Platform.dataDir = app.filesDir
        Platform.log = { Log.i("FluxMusic", it) }
        Platform.online = { caps(app)?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true }
        Platform.unmetered = {
            caps(app)?.let {
                it.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
                    (it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                        it.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) ||
                        it.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED))
            } == true
        }
        Platform.lan = {
            caps(app)?.let { it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || it.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) } == true
        }
        Platform.deviceName = android.provider.Settings.Global.getString(app.contentResolver, "device_name")?.takeIf { it.isNotBlank() } ?: Build.MODEL
        Platform.onPeers = { SyncService.update(app) }
        // Eski sürümlerle aynı SharedPreferences adları: telefondaki hesap ve ayarlar yerinde kalır.
        Platform.store = { name -> PrefsStore(app.getSharedPreferences(name, Context.MODE_PRIVATE)) }
        Platform.onLogout = {
            CookieManager.getInstance().removeAllCookies(null)
            CookieManager.getInstance().flush()
        }
        Platform.onDownloadsActive = { DownloadService.start(app) }
        Platform.downloadHls = { url, out, progress -> hlsToFile(url, out, progress) }
        // Giriş penceresinin (WebView) çerezleri: Google döndürdükçe orada tazeleniyor.
        Platform.freshYtCookie = {
            CookieManager.getInstance().getCookie("https://music.youtube.com")?.takeIf { it.contains("SAPISID=") }
        }
    }

    private fun caps(ctx: Context): NetworkCapabilities? {
        val cm = ctx.getSystemService(ConnectivityManager::class.java) ?: return null
        return cm.getNetworkCapabilities(cm.activeNetwork ?: return null)
    }
}

/** SharedPreferences üstünde KeyValue. Eski sürümler bazı değerleri Long yazmıştı: hepsi metin okunur. */
class PrefsStore(private val sp: SharedPreferences) : KeyValue {
    override fun get(key: String): String? = sp.all[key]?.toString()
    override fun put(key: String, value: String?) {
        sp.edit().apply { if (value == null) remove(key) else { remove(key); putString(key, value) } }.apply()
    }
    override fun clear() { sp.edit().clear().apply() }
}

/**
 * Oynatıcının çözdüğü adres: YouTube "ytm:<videoId>", yerel dosya yolu, SoundCloud "sch:<parçaId>"
 * (HLS akış listesi: SoundCloud tam parçaları artık neredeyse hep böyle veriyor) ya da "scm:<parçaId>"
 * (indirilmiş dosya, düz akış ya da YouTube'dan çalınan engelli parça; bkz. [ScHls]).
 */
fun Song.mediaItem(): MediaItem {
    val local = file?.let { java.io.File(it).exists() } == true
    val hls = isSc && !local && id !in ScHls.notHls
    val uri = when {
        isYt -> "ytm:$videoId"
        hls -> "sch:$scId"
        isSc -> "scm:$scId"
        else -> file ?: ""
    }
    val art = Library.artFile(id).takeIf { it.exists() }?.let { Uri.fromFile(it) }
        ?: thumb.takeIf { it.isNotEmpty() }?.let { Uri.parse(it) }
    return MediaItem.Builder()
        .setMediaId(id)
        .setUri(uri)
        .apply { if (hls) setMimeType(androidx.media3.common.MimeTypes.APPLICATION_M3U8) }
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(title)
                .setArtist(artist)
                .setArtworkUri(art)
                .setIsPlayable(true)
                .setIsBrowsable(false)
                .build()
        )
        .build()
}

fun mediaItemOf(id: String): MediaItem? = Library.get(id)?.mediaItem()

/** SoundCloud parçası HLS olarak çalınamıyor (düz akış, ülke engeli, indirilmiş): öğe "scm:" ile yeniden kurulur. */
object ScHls {
    class NotHls(msg: String) : java.io.IOException(msg)
    /** Bu oturumda HLS olmadığı anlaşılan parçalar (kitaplık kimliği). */
    val notHls: MutableSet<String> = java.util.Collections.synchronizedSet(HashSet())
}

/** İndirmeler sürerken uygulama arka plana atılsa da işlem ölmesin. */
class DownloadService : Service() {
    private val handler = Handler(Looper.getMainLooper())
    private val tick = object : Runnable {
        override fun run() {
            if (Downloads.active() == 0) {
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
                return
            }
            getSystemService(NotificationManager::class.java).notify(ID, build())
            handler.postDelayed(this, 1000)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val n = build()
        if (Build.VERSION.SDK_INT >= 29) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        else startForeground(ID, n)
        handler.removeCallbacks(tick)
        handler.postDelayed(tick, 1000)
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        handler.removeCallbacks(tick)
        super.onDestroy()
    }

    private fun build(): Notification {
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CH) == null) {
            nm.createNotificationChannel(NotificationChannel(CH, "İndirmeler", NotificationManager.IMPORTANCE_LOW))
        }
        val (done, total) = Downloads.summary()
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Builder(this, CH)
            .setSmallIcon(R.drawable.ic_stat)
            .setContentTitle("İndiriliyor")
            .setContentText("$done / $total şarkı")
            .setProgress(total.coerceAtLeast(1), done, false)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(open)
            .build()
    }

    companion object {
        private const val CH = "downloads"
        private const val ID = 7

        fun start(ctx: Context) {
            runCatching { ctx.startForegroundService(Intent(ctx, DownloadService::class.java)) }
                .onFailure { Logbook.add("ERR", "indirme servisi başlatılamadı: ${it.message}") }
        }
    }
}

/**
 * SoundCloud HLS parçasını indir. AAC (fMP4) birleşimi ileri sarılamaz; MediaExtractor + MediaMuxer
 * ile normal MP4'e (m4a) aktarılır, ses yeniden kodlanmaz. MP3 / Opus parçaları olduğu gibi birleşir.
 */
private fun hlsToFile(url: String, out: java.io.File, progress: (Double) -> Unit) {
    val frag = java.io.File(out.path + ".frag")
    try {
        val fmp4 = Hls.concat(url, frag) { progress(it * 0.97) }
        if (!fmp4) {
            out.delete()
            if (!frag.renameTo(out)) throw java.io.IOException("dosya taşınamadı")
            return
        }
        val ex = android.media.MediaExtractor()
        var mux: android.media.MediaMuxer? = null
        try {
            ex.setDataSource(frag.path)
            val track = (0 until ex.trackCount).firstOrNull {
                ex.getTrackFormat(it).getString(android.media.MediaFormat.KEY_MIME)?.startsWith("audio/") == true
            } ?: throw java.io.IOException("HLS: ses izi yok")
            ex.selectTrack(track)
            val fmt = ex.getTrackFormat(track)
            out.delete()
            val m = android.media.MediaMuxer(out.path, android.media.MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            mux = m
            val t = m.addTrack(fmt)
            m.start()
            val size = if (fmt.containsKey(android.media.MediaFormat.KEY_MAX_INPUT_SIZE)) fmt.getInteger(android.media.MediaFormat.KEY_MAX_INPUT_SIZE) else 0
            val buf = java.nio.ByteBuffer.allocate(maxOf(size, 256 * 1024))
            val info = android.media.MediaCodec.BufferInfo()
            while (true) {
                if (Thread.currentThread().isInterrupted) throw InterruptedException()
                val n = ex.readSampleData(buf, 0)
                if (n < 0) break
                info.set(0, n, ex.sampleTime, android.media.MediaCodec.BUFFER_FLAG_KEY_FRAME)
                m.writeSampleData(t, buf, info)
                ex.advance()
            }
            m.stop()
        } finally {
            runCatching { mux?.release() }
            ex.release()
        }
        progress(1.0)
    } finally {
        frag.delete()
    }
}
