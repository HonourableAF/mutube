//! Albums and artists derived from the local library.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::library::{Source, Track};

pub struct Album {
    pub name: String,
    /// The single artist, or "Various Artists" when the tracks differ.
    pub artist: String,
    /// Indices into the library, in play order (disc, track number, title).
    pub tracks: Vec<usize>,
    pub duration: f32,
}

pub struct Artist {
    pub name: String,
    /// Indices into the album list.
    pub albums: Vec<usize>,
    /// Indices into the library.
    pub tracks: Vec<usize>,
}

fn folder(t: &Track) -> PathBuf {
    match &t.source {
        Source::Local(p) => p.parent().map(|x| x.to_path_buf()).unwrap_or_default(),
        Source::Youtube(_) => PathBuf::new(),
    }
}

pub fn build(lib: &[Track]) -> (Vec<Album>, Vec<Artist>) {
    // an album = same album tag inside the same folder (so two "Greatest Hits" don't merge)
    let mut by_album: HashMap<(PathBuf, String), Vec<usize>> = HashMap::new();
    for (i, t) in lib.iter().enumerate() {
        if t.is_yt() {
            continue;
        }
        by_album.entry((folder(t), t.album.to_lowercase())).or_default().push(i);
    }
    let mut albums: Vec<Album> = by_album
        .into_values()
        .map(|mut idx| {
            idx.sort_by_key(|&i| {
                let t = &lib[i];
                (if t.disc == 0 { 1 } else { t.disc }, if t.no == 0 { 9999 } else { t.no }, t.title.to_lowercase())
            });
            let first = &lib[idx[0]];
            let same = idx.iter().all(|&i| lib[i].artist.to_lowercase() == first.artist.to_lowercase());
            Album {
                name: first.album.clone(),
                artist: if same { first.artist.clone() } else { "Various Artists".into() },
                duration: idx.iter().map(|&i| lib[i].duration).sum(),
                tracks: idx,
            }
        })
        .collect();
    albums.sort_by_key(|a| (a.artist.to_lowercase(), a.name.to_lowercase()));

    let mut by_artist: HashMap<String, Artist> = HashMap::new();
    for (i, t) in lib.iter().enumerate() {
        if t.is_yt() {
            continue;
        }
        let e = by_artist.entry(t.artist.to_lowercase()).or_insert_with(|| Artist {
            name: t.artist.clone(),
            albums: vec![],
            tracks: vec![],
        });
        e.tracks.push(i);
    }
    for (ai, a) in albums.iter().enumerate() {
        let mut seen: Vec<String> = Vec::new();
        for &ti in &a.tracks {
            let key = lib[ti].artist.to_lowercase();
            if seen.contains(&key) {
                continue;
            }
            seen.push(key.clone());
            if let Some(ar) = by_artist.get_mut(&key) {
                ar.albums.push(ai);
            }
        }
    }
    let mut artists: Vec<Artist> = by_artist.into_values().collect();
    artists.sort_by_key(|a| a.name.to_lowercase());
    (albums, artists)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(title: &str, artist: &str, album: &str, dir: &str, no: u32) -> Track {
        Track {
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration: 100.0,
            source: Source::Local(PathBuf::from(format!("{dir}/{title}.mp3"))),
            no,
            disc: 1,
            mtime: 0,
            art: 1,
            tech: 0,
        }
    }

    #[test]
    fn groups_albums_and_artists() {
        let lib = vec![
            t("B side", "Daft Punk", "Discovery", "/m/dp", 2),
            t("A side", "Daft Punk", "Discovery", "/m/dp", 1),
            t("Solo", "Daft Punk", "Homework", "/m/hw", 1),
            t("Hit 1", "X", "Greatest Hits", "/m/x", 1),
            t("Hit 2", "Y", "Greatest Hits", "/m/x", 2),
            t("Other", "Z", "Greatest Hits", "/m/z", 1), // same title, different folder: separate album
        ];
        let (albums, artists) = build(&lib);
        assert_eq!(albums.len(), 4);
        let disc = albums.iter().find(|a| a.name == "Discovery").unwrap();
        assert_eq!(disc.tracks, vec![1, 0], "ordered by track number");
        assert_eq!(disc.duration, 200.0);
        let va = albums.iter().find(|a| a.tracks.len() == 2 && a.name == "Greatest Hits").unwrap();
        assert_eq!(va.artist, "Various Artists");
        let dp = artists.iter().find(|a| a.name == "Daft Punk").unwrap();
        assert_eq!(dp.tracks.len(), 3);
        assert_eq!(dp.albums.len(), 2);
        assert_eq!(artists.len(), 4);
    }
}
