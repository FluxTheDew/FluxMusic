//! Öneriler: sıranın ilk internet şarkısının radyosu (SoundCloud'da benzer parçalar). Listede görünen ile sıraya giren aynıdır.
//! Kendi eklediğin şarkılar listeyi tazeler, öneriden eklenenler tazelemez.

use crate::player::{Add, Player, shuffle};
use crate::store::{PREFS, Song, log, pref, pref_on, song, upsert};
use crate::sc;
use crate::yt::{self, Chip};
use regex::Regex;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

#[derive(Default)]
pub struct View {
    pub songs: Vec<Song>,
    pub chips: Vec<Chip>,
    pub chip: Option<usize>,
    pub busy: bool,
}

#[derive(Default)]
pub struct Suggest {
    pub view: Arc<View>,
    pending: Vec<Song>,
    chips: Vec<Chip>,
    chip: Option<usize>,
    anchor: Option<String>,
    last: Vec<String>,
    from_here: HashSet<String>,
    busy: bool,
    /// Liste gelince hemen sıraya ekle (true: ve çal).
    waiting: Option<bool>,
}

impl Suggest {
    fn publish(&mut self) {
        let (songs, chips) = (self.pending.clone(), self.chips.clone());
        self.view = Arc::new(View { songs, chips, chip: self.chip, busy: self.busy });
    }
}

/// Son gösterilen önerilerin [`song_key`]'leri, eskiden yeniye. Kapanıp açılınca da hatırlanır:
/// aynı şarkıdan başlayınca hep aynı öneriler gelmesin.
fn recent() -> Vec<String> {
    serde_json::from_str(&pref("suggested")).unwrap_or_default()
}

fn remember(songs: &[Song]) {
    let new: Vec<String> = songs.iter().map(|s| song_key(&s.title, &s.artist)).collect();
    let mut all = recent();
    all.retain(|k| !new.contains(k));
    all.extend(new);
    all.drain(..all.len().saturating_sub(300));
    PREFS.set("suggested", &serde_json::json!(all).to_string());
}

/// Öneri tohumu olabilir (internetten çalınan şarkı).
fn is_seed(id: &str) -> bool {
    id.starts_with("yt:") || id.starts_with("sc:")
}

impl Player {
    /// Sıra değişti, şarkı geçti, sıra bitti ya da tekrar değişti.
    pub fn queue_changed(&mut self) {
        let prev: HashSet<String> = std::mem::replace(&mut self.suggest.last, self.items.clone()).into_iter().collect();
        if !pref_on("radio") {
            if self.suggest.anchor.is_some() {
                self.suggest = Suggest::default();
            }
            return;
        }
        let first = self.items.iter().find(|i| is_seed(i)).cloned();
        if first != self.suggest.anchor {
            let last = std::mem::take(&mut self.suggest.last);
            // Süren istek varsa sonucu tohum değiştiği için zaten atılacak.
            self.suggest = Suggest { anchor: first.clone(), last, ..Default::default() };
            self.suggest.publish();
            self.fetch(first.into_iter().collect(), true);
            return;
        }
        let s = &mut self.suggest;
        let offered: HashSet<&String> = s.pending.iter().map(|p| &p.id).collect();
        let added: Vec<&String> = self.items.iter().filter(|i| !prev.contains(*i) && is_seed(i)).collect();
        let (taken, own): (Vec<&String>, Vec<&String>) = added.into_iter().partition(|i| offered.contains(i));
        s.from_here.extend(taken.into_iter().cloned());
        let own: Vec<String> = own.into_iter().filter(|i| !s.from_here.contains(*i)).cloned().collect();
        let before = s.pending.len();
        s.pending.retain(|p| !self.items.contains(&p.id));
        if s.pending.len() != before {
            s.publish();
        }
        if !own.is_empty() && !prev.is_empty() {
            let mut seeds: Vec<String> = own.into_iter().rev().take(2).collect();
            seeds.extend(self.current().filter(|c| is_seed(c) && !seeds.contains(c)).cloned().into_iter().collect::<Vec<_>>());
            self.fetch(seeds, true);
        } else if self.radio_on() && self.ended() && !self.items.is_empty() && !self.has_next() {
            self.suggest_next(true);
        }
    }

    /// Önerilerden sıradakini sıraya koy; liste boşsa önce getir.
    pub fn suggest_next(&mut self, play: bool) {
        self.suggest.pending.retain(|p| !self.items.contains(&p.id));
        if self.suggest.pending.is_empty() {
            self.suggest.waiting = Some(play);
            let seeds = self.seeds();
            return self.fetch(seeds, false);
        }
        let s = self.suggest.pending.remove(0);
        self.suggest.from_here.insert(s.id.clone());
        remember(std::slice::from_ref(&s));
        self.suggest.publish();
        upsert(std::slice::from_ref(&s));
        self.enqueue(vec![s.id], Add::End);
        if play {
            self.jump(self.items.len() - 1);
        }
    }

    /// Tohum: çalan şarkı + sıradan rastgele ikisi.
    fn seeds(&self) -> Vec<String> {
        let cur = self.current().filter(|c| is_seed(c)).cloned();
        let mut rest: Vec<String> = self.items.iter().filter(|i| is_seed(i) && Some(*i) != cur.as_ref()).cloned().collect();
        shuffle(&mut rest);
        cur.into_iter().chain(rest).take(3).collect()
    }

    /// Farklı tohumlarla yeni öneriler: aynı tohumun radyosu hep aynı şarkıları verir.
    pub fn refresh_suggestions(&mut self) {
        let mut old = std::mem::take(&mut self.suggest.pending);
        remember(&old);
        shuffle(&mut old);
        let mut seeds = self.seeds();
        if old.len() >= 2 {
            seeds.truncate(1);
            seeds.extend(old.into_iter().take(2).map(|s| s.id));
        }
        self.suggest.publish();
        self.fetch(seeds, true);
    }

    pub fn set_chip(&mut self, i: Option<usize>) {
        self.suggest.chip = i.filter(|i| *i < self.suggest.chips.len());
        self.suggest.pending.clear();
        self.suggest.publish();
        let seeds = self.seeds();
        self.fetch(seeds, true);
    }

    fn fetch(&mut self, seeds: Vec<String>, replace: bool) {
        if self.suggest.busy || seeds.is_empty() || cfg!(test) {
            return;
        }
        self.suggest.busy = true;
        self.suggest.publish();
        let anchor = self.suggest.anchor.clone();
        let sel = self.suggest.chip;
        let chip = sel.and_then(|i| self.suggest.chips.get(i).cloned());
        std::thread::spawn(move || {
            // Düğmeler (Keşfet, Sakin…) yalnız YouTube tohumunda anlamlı.
            let chip = chip.filter(|_| seeds[0].starts_with("yt:"));
            let n = if chip.is_some() { 1 } else { seeds.len() };
            let mut chips = vec![];
            let mut lists = vec![];
            for (i, s) in seeds.iter().take(n).enumerate() {
                let found = match s.strip_prefix("yt:") {
                    Some(v) => yt::radio(v, chip.as_ref()),
                    None => sc::related(s).map(|l| (l, vec![])),
                };
                match found {
                    Ok((mut songs, c)) => {
                        if i == 0 {
                            chips = c;
                        }
                        // YouTube aynı şarkıya hep aynı listeyi aynı sırayla veriyor.
                        shuffle(&mut songs);
                        lists.push(songs);
                    }
                    Err(e) => log("ERR", format!("öneri alınamadı: {e}")),
                }
            }
            // Tek tohumun havuzu dar: içinden rastgele bir şarkının radyosu da karışsın.
            if n == 1
                && chip.is_none()
                && let Some(v) = lists.first().and_then(|l| l.iter().find(|s| s.id != seeds[0])?.id.strip_prefix("yt:"))
                && let Ok((mut songs, _)) = yt::radio(v, None)
            {
                shuffle(&mut songs);
                lists.push(songs);
            }
            crate::player::post(move |p| {
                if p.suggest.anchor != anchor {
                    return; // bu arada başka sıra başlatıldı
                }
                p.suggest.busy = false;
                if p.suggest.chip != sel {
                    let seeds = p.seeds();
                    return p.fetch(seeds, true); // beklerken başka düğme seçildi
                }
                if sel.is_none() && !chips.is_empty() {
                    p.suggest.chips = chips;
                }
                if replace {
                    p.suggest.pending.clear();
                }
                p.fill(&interleave(lists, &seeds), &recent());
                p.suggest.publish();
                if let Some(play) = p.suggest.waiting.take()
                    && !p.suggest.pending.is_empty() && !p.has_next() {
                        p.suggest_next(play || p.ended());
                    }
            });
        });
    }

    /// Sırada ya da listede olmayanları (en çok 30) listeye koy. Yakında gösterilmiş olanlar ancak
    /// yeni şarkı azsa girer, en eski gösterilen önce.
    fn fill(&mut self, from: &[Song], recent: &[String]) {
        let mut keys: HashSet<String> = self.items.iter().filter_map(|i| song(i)).map(|s| song_key(&s.title, &s.artist)).collect();
        keys.extend(self.suggest.pending.iter().map(|s| song_key(&s.title, &s.artist)));
        let mut old = vec![];
        for s in from {
            let k = song_key(&s.title, &s.artist);
            if !keys.insert(k.clone()) {
                continue;
            }
            match recent.iter().position(|r| *r == k) {
                Some(at) => old.push((at, s)),
                None if self.suggest.pending.len() < 30 => self.suggest.pending.push(s.clone()),
                None => break,
            }
        }
        old.sort_by_key(|o| o.0);
        let room = 10usize.saturating_sub(self.suggest.pending.len());
        self.suggest.pending.extend(old.into_iter().take(room).map(|o| o.1.clone()));
    }
}

/// Listenin rastgele üç YouTube şarkısına benzeyen, listede olmayan en çok 20 şarkı.
pub fn similar(songs: &[Song]) -> Vec<Song> {
    let mut seeds: Vec<String> = songs.iter().filter(|s| s.id.starts_with("yt:")).map(|s| s.id.clone()).collect();
    shuffle(&mut seeds);
    seeds.truncate(3);
    let lists = seeds.iter().filter_map(|s| yt::radio(&s[3..], None).ok()).map(|r| r.0).collect();
    let mut keys: HashSet<String> = songs.iter().map(|s| song_key(&s.title, &s.artist)).collect();
    let mut out = interleave(lists, &songs.iter().map(|s| s.id.clone()).collect::<Vec<_>>());
    out.retain(|s| keys.insert(song_key(&s.title, &s.artist)));
    out.truncate(20);
    out
}

/// Tohumların radyolarını sırayla karıştır: biri baskın olmasın.
fn interleave(lists: Vec<Vec<Song>>, seeds: &[String]) -> Vec<Song> {
    let mut seen: HashSet<String> = seeds.iter().cloned().collect();
    let max = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mixed = (0..max).flat_map(|k| lists.iter().filter_map(move |l| l.get(k)));
    mixed.filter(|s| seen.insert(s.id.clone())).cloned().collect()
}

/// Aynı şarkının farklı yüklemeleri (aynı ad + sanatçı) aynı anahtarı verir.
fn song_key(title: &str, artist: &str) -> String {
    static NOISE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\(.*?\)|\[.*?\]|\b(official|video|audio|lyrics?|music|hd|4k|klip|sözleri|visuali[sz]er|remaster(ed)?)\b").unwrap()
    });
    static PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").unwrap());
    static LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",|&| ve | feat| ft\.").unwrap());
    static DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s[-–—]\s").unwrap());
    let n = |x: &str| PUNCT.replace_all(&NOISE.replace_all(&x.to_lowercase(), " "), " ").trim().to_owned();
    let lead = |x: &str| n(LEAD.splitn(&x.to_lowercase(), 2).next().unwrap_or(""));
    let by = lead(artist);
    // Klip yüklemeleri: "Sanatçı - Şarkı (Official Music Video)" ile "Şarkı" aynı.
    if let [l, r] = DASH.splitn(title, 2).collect::<Vec<_>>()[..]
        && !n(l).is_empty() && !n(r).is_empty() {
            return if n(r) == by { format!("{}|{by}", n(l)) } else { format!("{}|{}", n(r), lead(l)) };
        }
    format!("{}|{by}", n(title))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_song_from_different_uploads_has_one_key() {
        let k = song_key("Creep", "Radiohead");
        for (t, a) in [("Radiohead - Creep (Official Music Video)", "Radiohead"), ("Creep [Remastered]", "Radiohead"), ("Creep - Radiohead", "Radiohead"), ("CREEP", "Radiohead & X")] {
            assert_eq!(song_key(t, a), k, "{t}");
        }
        assert_ne!(song_key("Creep", "TLC"), k);
        assert_ne!(song_key("No Surprises", "Radiohead"), k);
    }

    #[test]
    fn recently_shown_songs_come_last() {
        let l: Vec<Song> = (0..14).map(|i| Song { id: format!("yt:{i}"), title: format!("t{i}"), ..Default::default() }).collect();
        let key = |i: usize| song_key(&l[i].title, "");
        let mut p = Player::new(100);
        // 9'u yakında gösterildi: 5 yeni şarkı önce, kalan 5 yer en eskilerle dolar.
        p.fill(&l, &(0..9).rev().map(key).collect::<Vec<_>>());
        let ids: Vec<&str> = p.suggest.pending.iter().map(|s| &s.id[3..]).collect();
        assert_eq!(ids, ["9", "10", "11", "12", "13", "8", "7", "6", "5", "4"]);
    }

    #[test]
    fn radios_are_mixed_without_seeds_or_repeats() {
        let l = |s: &str| s.chars().map(|c| Song { id: c.to_string(), ..Default::default() }).collect::<Vec<_>>();
        let out = interleave(vec![l("sab"), l("axyz")], &["s".into()]);
        assert_eq!(out.iter().map(|s| s.id.as_str()).collect::<String>(), "axbyz");
    }
}
