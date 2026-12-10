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
        // Eski sürümlerle aynı SharedPreferences adları: telefondaki hesap ve ayarlar yerinde kalır.
        Platform.store = { name -> PrefsStore(app.getSharedPreferences(name, Context.MODE_PRIVATE)) }
        Platform.onLogout = {
            CookieManager.getInstance().removeAllCookies(null)
            CookieManager.getInstance().flush()
        }
        Platform.onDownloadsActive = { DownloadService.start(app) }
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

/** Oynatıcının çözdüğü adres: YouTube "ytm:<videoId>", SoundCloud "scm:<parçaId>", yerel dosya yolu. */
fun Song.mediaItem(): MediaItem {
    val uri = when {
        isYt -> "ytm:$videoId"
        isSc -> "scm:$scId"
        else -> file ?: ""
    }
    val art = Library.artFile(id).takeIf { it.exists() }?.let { Uri.fromFile(it) }
        ?: thumb.takeIf { it.isNotEmpty() }?.let { Uri.parse(it) }
    return MediaItem.Builder()
        .setMediaId(id)
        .setUri(uri)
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
