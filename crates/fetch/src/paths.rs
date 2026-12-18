/// The MPD path of a file Lidarr keeps under `root` (its root folder, which is MPD's music
/// directory), if it is under it.
pub fn in_library(root: &str, path: &str) -> Option<String> {
    let root = root.trim_end_matches('/');
    let rest = path.strip_prefix(root)?.strip_prefix('/')?;
    (!rest.is_empty()).then(|| rest.to_string())
}

/// The top folder of an MPD path: the artist's, in Lidarr's layout. Rescanning it picks up a new
/// album with all its discs.
pub fn artist_folder(uri: &str) -> &str {
    uri.split('/').next().unwrap_or(uri)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_lidarr_paths_to_mpd() {
        let file = "/data/Music/Emptyset/Ash (2023)/Emptyset - Ash - 01 - Flint.flac";
        assert_eq!(in_library("/data/Music", file).unwrap(), "Emptyset/Ash (2023)/Emptyset - Ash - 01 - Flint.flac");
        assert_eq!(in_library("/data/Music/", file).unwrap(), "Emptyset/Ash (2023)/Emptyset - Ash - 01 - Flint.flac");
        assert_eq!(in_library("/data/Musique", file), None);
        assert_eq!(in_library("/data/Mus", file), None);
        assert_eq!(in_library("/data/Music", "/data/Music/"), None);
        assert_eq!(artist_folder("Emptyset/Ash (2023)/01.flac"), "Emptyset");
    }
}
