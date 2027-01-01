package com.flux.music

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.os.Build
import android.os.IBinder

/**
 * Eşleşmiş cihaz varken uygulama kapalıyken de eşitlemeyi sürdürür. Android, arka planda ağ dinleyen
 * uygulamadan sürekli bildirim istiyor; bildirim sessizdir.
 */
class SyncService : Service() {
    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onLinkPropertiesChanged(network: Network, lp: LinkProperties) = Sync.networkChanged()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        Sync.start()
        getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val n = build()
        val shown = runCatching {
            if (Build.VERSION.SDK_INT >= 29) startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE) else startForeground(ID, n)
        }
        // Sistem arka planda yeniden başlatmaya izin vermediyse uygulama açılınca sürer.
        if (shown.isFailure || !Sync.paired()) stopSelf()
        return START_STICKY
    }

    override fun onDestroy() {
        runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network) }
        if (!Sync.open) Sync.stop()
        super.onDestroy()
    }

    private fun build(): Notification {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CH, "Cihazlar arası eşitleme", NotificationManager.IMPORTANCE_MIN).apply { setShowBadge(false) })
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Builder(this, CH)
            .setSmallIcon(R.drawable.ic_stat)
            .setContentTitle("İstatistikler eşitleniyor")
            .setContentText("Eşleşen cihazlarınla, aynı ağdayken")
            .setOngoing(true)
            .setContentIntent(open)
            .build()
    }

    companion object {
        private const val CH = "sync"
        private const val ID = 8

        /** Eşleşmiş cihaz varsa çalışsın, yoksa dursun. */
        fun update(ctx: Context) {
            val i = Intent(ctx, SyncService::class.java)
            runCatching { if (Sync.paired()) ctx.startForegroundService(i) else ctx.stopService(i) }
                .onFailure { Logbook.add("ERR", "eşitleme servisi başlatılamadı: ${it.message}") }
        }
    }
}

class SyncStarter : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (Sync.paired()) SyncService.update(context)
    }
}
