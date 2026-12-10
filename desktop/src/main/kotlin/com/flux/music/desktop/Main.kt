package com.flux.music.desktop

import com.flux.music.Downloads
import com.flux.music.Library
import com.flux.music.Logbook
import com.flux.music.Platform
import com.flux.music.Prefs
import com.flux.music.Sc
import com.flux.music.Yt
import com.flux.music.YtAccount
import java.io.File

/**
 * Masaüstü çekirdeği: kitaplık + YouTube + mpv oynatıcı + arayüzü sunan yerel sunucu.
 * Kullanım: fluxtube-desktop [--web <arayüz klasörü>] [--port <n>] [--data <klasör>]
 * Hazır olunca tek satır yazar: FLUX_READY http://127.0.0.1:<port>/?t=<anahtar>
 * (Pencere başlatıcı bu adresi açar: Linux'ta dist/fluxtube-music, Windows'ta FluxMusic.exe.)
 */
fun main(args: Array<String>) {
    fun arg(name: String) = args.indexOf(name).takeIf { it >= 0 }?.let { args.getOrNull(it + 1) }

    val home = System.getProperty("user.home")
    // Veriler: Linux'ta ~/.local/share/fluxtube-music, Windows'ta %APPDATA%\fluxtube-music.
    val defaultData = if (Desktop.windows) File(System.getenv("APPDATA") ?: "$home/AppData/Roaming", "fluxtube-music").path
        else System.getenv("XDG_DATA_HOME")?.let { "$it/fluxtube-music" } ?: "$home/.local/share/fluxtube-music"
    Platform.dataDir = File(arg("--data") ?: defaultData).apply { mkdirs() }
    Platform.log = { System.err.println(it) }
    Prefs.init()
    Library.init(Platform.dataDir)
    YtAccount.init()
    Sc.init()
    Yt.init()
    Platform.onDownloadsActive = {} // masaüstünde arka plan servisi gerekmez
    Platform.downloadHls = { url, out, progress -> Desktop.hls(url, out, progress) }

    // Pencere beklenmedik biçimde kapanırsa (çökme, görev yöneticisi) çekirdek ve mpv arkada kalmasın.
    arg("--parent")?.toLongOrNull()?.let { pid ->
        ProcessHandle.of(pid).ifPresent { it.onExit().thenRun { System.exit(0) } }
    }

    val web = File(arg("--web") ?: Desktop.home?.let { File(it, "web").path } ?: "app/src/main/assets/web")
    require(File(web, "index.html").isFile) { "arayüz bulunamadı: ${web.absolutePath}" }

    val pid = ProcessHandle.current().pid()
    val runtime = File(System.getenv("XDG_RUNTIME_DIR") ?: System.getProperty("java.io.tmpdir"))
    val player = MpvPlayer(
        if (Desktop.windows) "\\\\.\\pipe\\fluxtube-mpv-$pid" else File(runtime, "fluxtube-mpv-$pid.sock").absolutePath,
    )
    player.start()
    DiscordRpc(player).start()
    Updater.current = Main::class.java.`package`?.implementationVersion ?: "dev"
    Updater.startAuto()

    val version = Main::class.java.`package`?.implementationVersion ?: "dev"
    val server = Server(web, Bridge(player, version), arg("--port")?.toInt() ?: 0)
    server.start()
    Logbook.add("SYS", "masaüstü hazır (sürüm $version)")

    Runtime.getRuntime().addShutdownHook(Thread {
        Downloads.cancelAll()
        player.stop()
        server.stop()
        // İndirilmiş güncelleme kapanırken yerine konur (çalışırken jar'lar değiştirilmez).
        runCatching { Updater.applyStaged() }.onFailure { System.err.println("güncelleme kurulamadı: ${it.message}") }
    })
    println("FLUX_READY http://127.0.0.1:${server.port}/?t=${server.token}")
    System.out.flush()
    // Pencere kapanınca süreç sonlanır; o zamana kadar bekle.
    java.util.concurrent.CountDownLatch(1).await()
}

private object Main
