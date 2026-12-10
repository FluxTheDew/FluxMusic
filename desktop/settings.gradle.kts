// Masaüstü (Linux, Windows) uygulamasının JVM tarafı. Android derlemesinden bağımsız;
// ortak kod ../core'dan gelir, arayüz ../app/src/main/assets/web'den.
pluginManagement {
    repositories {
        gradlePluginPortal()
        mavenCentral()
    }
}
dependencyResolutionManagement {
    repositories {
        mavenCentral()
        maven("https://jitpack.io") // NewPipeExtractor
    }
}
rootProject.name = "fluxtube-desktop"
