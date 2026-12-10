plugins {
    kotlin("jvm") version "2.0.21"
    application
}

kotlin {
    jvmToolchain(21)
    sourceSets["main"].kotlin.srcDir("../core/src/main/kotlin")
}

dependencies {
    implementation("com.github.teamnewpipe:NewPipeExtractor:v0.27.1")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("org.json:json:20240303") // Android'de yerleşik, masaüstünde değil
    implementation("org.xerial:sqlite-jdbc:3.46.1.3") // varsayılan tarayıcının (Firefox/Zen) çerez dosyası
    testImplementation(kotlin("test"))
}

application {
    mainClass.set("com.flux.music.desktop.MainKt")
    // Günlük her zaman UTF-8 (Türkçe harfler bozulmasın).
    applicationDefaultJvmArgs = listOf(
        "-Dstdout.encoding=UTF-8", "-Dstderr.encoding=UTF-8", "-Xmx256m",
        // Masaüstü çekirdeği küçük: düşük bellekli çöp toplayıcı, tek derleyici katmanı, küçük yığınlar.
        "-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1", "-Xss512k", "-XX:-UsePerfData",
        "-XX:MinHeapFreeRatio=10", "-XX:MaxHeapFreeRatio=30",
    )
}

// Sürüm: CI'da APK ile aynı (0.1.<çalıştırma no>), yerelde "dev". Güncelleme denetimi bunu kullanır.
version = System.getenv("GITHUB_RUN_NUMBER")?.let { "0.1.$it" } ?: "dev"

tasks.jar {
    manifest { attributes("Implementation-Version" to project.version) }
}

// Linux paketi: çekirdek + arayüz + pencere başlatıcı + .desktop + kurulum betiği.
// (Windows paketi: windows/package.ps1 — FluxMusic.exe + küçültülmüş Java + mpv.)
distributions {
    main {
        contents {
            from("../app/src/main/assets/web") { into("web") }
            from("dist/fluxtube-music") { into("bin"); filePermissions { unix("755") } }
            from("dist/install.sh") { filePermissions { unix("755") } }
            from(files("dist/fluxtube-music.desktop", "dist/fluxtube-music.png")) { into("share") }
            from("dist/icons") { into("share/icons") }
        }
    }
}
tasks.distTar {
    archiveFileName.set("FluxTube-Music-linux.tar.gz")
    compression = Compression.GZIP
    eachFile { path = path.replaceFirst(Regex("^[^/]+/"), "FluxTube-Music/") }
    includeEmptyDirs = false
}
