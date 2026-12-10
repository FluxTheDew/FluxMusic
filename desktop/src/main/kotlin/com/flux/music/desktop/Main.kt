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
 * (Tauri penceresi bu adresi açar.)
 */
fun main(args: Array<String>) {
    fun arg(name: String) = args.indexOf(name).takeIf { it >= 0 }?.let { args.getOrNull(it + 1) }

    val home = System.getProperty("user.home")
    Platform.dataDir = File(arg("--data") ?: System.getenv("XDG_DATA_HOME")?.let { "$it/fluxtube-music" }
        ?: "$home/.local/share/fluxtube-music").apply { mkdirs() }
    Platform.log = { System.err.println(it) }
    Prefs.init()
    Library.init(Platform.dataDir)
    YtAccount.init()
    Sc.init()
    Yt.init()
    Platform.onDownloadsActive = {} // masaüstünde arka plan servisi gerekmez
    Platform.downloadHls = { url, out, _ -> Desktop.ffmpegHls(url, out) }

    val web = File(arg("--web") ?: "app/src/main/assets/web")
    require(File(web, "index.html").isFile) { "arayüz bulunamadı: ${web.absolutePath}" }

    val runtime = File(System.getenv("XDG_RUNTIME_DIR") ?: System.getProperty("java.io.tmpdir"))
    val player = MpvPlayer(File(runtime, "fluxtube-mpv-${ProcessHandle.current().pid()}.sock"))
    player.start()

    val version = Main::class.java.`package`?.implementationVersion ?: "dev"
    val server = Server(web, Bridge(player, version), arg("--port")?.toInt() ?: 0)
    server.start()
    Logbook.add("SYS", "masaüstü hazır (sürüm $version)")

    Runtime.getRuntime().addShutdownHook(Thread {
        Downloads.cancelAll()
        player.stop()
        server.stop()
    })
    println("FLUX_READY http://127.0.0.1:${server.port}/?t=${server.token}")
    System.out.flush()
    // Pencere (Tauri) kapatınca süreç sonlanır; o zamana kadar bekle.
    java.util.concurrent.CountDownLatch(1).await()
}

private object Main
