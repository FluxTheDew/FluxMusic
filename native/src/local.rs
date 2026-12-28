//! Yerel müzik: seçilen klasördeki (yoksa ~/Music) ses dosyaları. Kimlikleri "local:<dosya yolu>".

use crate::store::{Song, lib, pref, replace_local};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const EXT: [&str; 8] = ["mp3", "flac", "m4a", "ogg", "opus", "wav", "aac", "webm"];

pub fn root() -> PathBuf {
    let own = PathBuf::from(pref("localDir"));
    if own.is_dir() { own } else { std::env::home_dir().unwrap_or_default().join("Music") }
}

/// Klasörü tara, kitaplığı güncelle; bulunan sayısı.
pub fn scan() -> usize {
    // Uygulamanın indirdikleri zaten kitaplıkta: yerel diye ikinci kez eklenmesin.
    let mine: HashSet<PathBuf> = lib().songs.values().filter(|s| s.remote()).filter_map(|s| s.file.as_ref().map(Into::into)).collect();
    let mut found = vec![];
    walk(&root(), &mine, 0, &mut found);
    replace_local(&found);
    found.len()
}

fn walk(dir: &Path, skip: &HashSet<PathBuf>, depth: usize, out: &mut Vec<Song>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let hidden = e.file_name().to_string_lossy().starts_with('.');
        // Derinlik sınırı: kendine dönen bağlantı sonsuza kadar taranmasın.
        if path.is_dir() {
            if !hidden && depth < 12 {
                walk(&path, skip, depth + 1, out);
            }
        } else if path.extension().is_some_and(|x| EXT.contains(&x.to_string_lossy().to_lowercase().as_str())) && !skip.contains(&path) {
            out.extend(to_song(&path));
        }
    }
}

fn to_song(path: &Path) -> Option<Song> {
    let base = path.file_stem()?.to_string_lossy().into_owned();
    let (artist, title) = base.split_once(" - ").unwrap_or(("", &base));
    let file = path.to_str()?.to_owned();
    let time = path.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    Some(Song {
        id: format!("local:{file}"),
        title: title.trim().into(),
        artist: artist.trim().into(),
        file: Some(file),
        added_at: time.map_or(0, |d| d.as_millis() as i64),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_music_and_skips_hidden_and_downloaded() {
        let d = crate::store::dir().join("yerel");
        for f in ["Sıla - Yan Benimle.MP3", "alt/tek.flac", ".gizli/x.mp3", "inen.m4a", "kapak.jpg"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let mut out = vec![];
        walk(&d, &HashSet::from([d.join("inen.m4a")]), 0, &mut out);
        let mut names: Vec<_> = out.iter().map(|s| (s.artist.as_str(), s.title.as_str())).collect();
        names.sort();
        assert_eq!(names, [("", "tek"), ("Sıla", "Yan Benimle")]);
    }
}
