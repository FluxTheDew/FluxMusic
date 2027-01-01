//! Flux Music'in yerel masaüstü sürümü: YouTube Music ve SoundCloud'a doğrudan bağlanır, sesi mpv çalar,
//! arayüzü GPUI çizer. Tarayıcı, yerel sunucu ya da Java yok.

// Windows'ta arkada konsol penceresi açılmasın.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod discord;
mod downloads;
mod local;
mod login;
mod os;
mod player;
mod remote;
mod sc;
mod stats;
mod store;
mod suggest;
mod sync;
mod ui;
mod update;
mod video;
mod yt;

fn main() {
    os::init();
    store::catch_panics();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = args.iter().position(|a| a == "--data").and_then(|i| args.get(i + 1)).map(Into::into);
    // Penceresiz kopya: istatistikleri diğer cihazlarla eşitler, uygulama kapalıyken de sürer.
    if args.iter().any(|a| a == "--sync") {
        return sync::run(data);
    }
    // Tek kopya çalışsın: iki kopya aynı kitaplık dosyasını ezer.
    let result = store::init(data).and_then(|()| store::single_instance()).and_then(|lock| player::start().map(|()| lock));
    match result {
        Ok(lock) => {
            stats::recover();
            sync::app_open();
            discord::start();
            update::start();
            ui::run();
            player::stop();
            store::flush();
            drop(lock);
            if let Some(e) = ui::FAILED.get() {
                os::alert(e);
                std::process::exit(1);
            }
            if ui::RESTART.load(std::sync::atomic::Ordering::Relaxed) {
                update::relaunch();
            }
        }
        // Zaten açıksa ikona tıklamak açık olan pencereyi getirsin.
        Err(e) if e == store::ALREADY_OPEN && os::show_running() => {}
        Err(e) => {
            store::log("ERR", &e);
            os::alert(&e);
            std::process::exit(1);
        }
    }
}
