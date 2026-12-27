//! The music library: MPD scans and reads tags (so anything listed is
//! something MPD can play); this crate projects its database into SQLite for
//! album grouping, instant search and a pre-rendered artwork cache.

mod art;
mod db;
mod group;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use virgil_fetch::{lidarr::Lidarr, paths};

use anyhow::Context;
use rusqlite::Connection;
use tokio::sync::{Notify, watch};
use tracing::{debug, info, warn};
use virgil_core::{Album, AlbumDetail, LibraryStatus, SearchResults};
use virgil_engine_mpd::{Entry, MpdEngine, Song};

/// Artwork changes are published in batches of this many albums: each batch has every open page
/// fetch the album list again.
const ART_BATCH: usize = 50;

#[derive(Clone)]
pub struct Library {
    inner: Arc<Inner>,
}

struct Inner {
    db: Mutex<Connection>,
    mpd: MpdEngine,
    art_dir: PathBuf,
    index: RwLock<db::Index>,
    status: watch::Sender<LibraryStatus>,
    sync_requested: Notify,
    /// Every cover has had its thumbnails completed once since Virgil started.
    sizes_completed: AtomicBool,
}

fn unix_now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

/// Folders and files systems leave behind that are never music.
const JUNK: [&str; 7] =
    [".DS_Store", ".AppleDouble", ".Trashes", ".Spotlight-V100", ".fseventsd", ".TemporaryItems", "@eaDir"];

/// Not music, though MPD may list it: above all the `._name` files macOS
/// leaves on non-Mac drives (MPD takes `._01 Song.flac` for a song), and the
/// system folders in [`JUNK`]. Other names starting with a dot are kept:
/// "...And Justice for All" is an album.
fn hidden(uri: &str) -> bool {
    uri.rsplit('/').next().is_some_and(|name| name.starts_with("._") || JUNK.contains(&name))
}

impl Library {
    /// Opens (or creates) `data_dir/library.db` and starts the background
    /// worker. Nothing is scanned until [`Library::request_sync`].
    pub fn open(data_dir: &Path, mpd_addr: &str, lidarr: Option<Lidarr>) -> anyhow::Result<Self> {
        let art_dir = data_dir.join("art");
        std::fs::create_dir_all(&art_dir).with_context(|| format!("creating {}", art_dir.display()))?;
        let db_path = data_dir.join("library.db");
        let conn = Connection::open(&db_path).with_context(|| format!("opening {}", db_path.display()))?;
        db::init(&conn)?;
        let index = db::load_index(&conn)?;
        let status = db::status(&conn)?;
        let library = Self {
            inner: Arc::new(Inner {
                db: Mutex::new(conn),
                mpd: MpdEngine::bulk(mpd_addr),
                art_dir,
                index: RwLock::new(index),
                status: watch::Sender::new(status),
                sync_requested: Notify::new(),
                sizes_completed: AtomicBool::new(false),
            }),
        };
        library.spawn_worker(lidarr);
        Ok(library)
    }

    pub fn art_dir(&self) -> &Path {
        &self.inner.art_dir
    }

    pub fn status(&self) -> LibraryStatus {
        self.inner.status.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<LibraryStatus> {
        self.inner.status.subscribe()
    }

    /// Re-reads MPD's database. Requests made while a sync runs coalesce into one more.
    pub fn request_sync(&self) {
        self.inner.sync_requested.notify_one();
    }

    /// The album id and artwork key for a song URI.
    pub fn lookup(&self, uri: &str) -> Option<(String, Option<String>)> {
        let index = self.inner.index.read().expect("index lock");
        let album = index.album_of.get(uri)?;
        Some((album.clone(), index.art_of.get(album).cloned()))
    }

    pub async fn albums(&self) -> anyhow::Result<Vec<Album>> {
        self.db(|conn| db::albums(conn)).await
    }

    pub async fn album(&self, id: String) -> anyhow::Result<Option<AlbumDetail>> {
        self.db(move |conn| db::album(conn, &id)).await
    }

    pub async fn batch_album_uris(&self, ids: Vec<String>) -> anyhow::Result<Option<Vec<String>>> {
        self.db(move |conn| db::batch_album_uris(conn, &ids)).await
    }

    pub async fn album_uris(&self, id: String) -> anyhow::Result<Vec<String>> {
        self.db(move |conn| db::album_uris(conn, &id)).await
    }

    /// A song by `artist` (as an album's artist reads), if the library has any: where their music is.
    pub async fn artist_uri(&self, artist: String) -> anyhow::Result<Option<String>> {
        self.db(move |conn| db::artist_uri(conn, &artist)).await
    }

    pub async fn search(&self, query: String) -> anyhow::Result<SearchResults> {
        self.db(move |conn| db::search(conn, &query)).await
    }

    async fn db<R, F>(&self, f: F) -> anyhow::Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&mut Connection) -> rusqlite::Result<R> + Send + 'static,
    {
        let inner = self.inner.clone();
        let result = tokio::task::spawn_blocking(move || {
            let mut conn = inner.db.lock().expect("db lock");
            f(&mut conn)
        })
        .await?;
        Ok(result?)
    }

    fn publish(&self, status: LibraryStatus) {
        self.inner.status.send_if_modified(|current| {
            let status = LibraryStatus { scanning: current.scanning, ..status };
            let changed = *current != status;
            *current = status;
            changed
        });
    }

    fn set_scanning(&self, scanning: bool) {
        self.inner.status.send_if_modified(|current| {
            let changed = current.scanning != scanning;
            current.scanning = scanning;
            changed
        });
    }

    fn spawn_worker(&self, lidarr: Option<Lidarr>) {
        let library = self.clone();
        tokio::spawn(async move {
            loop {
                let scan = tokio::select! {
                    _ = library.inner.sync_requested.notified() => true,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)) => false,
                };
                library.set_scanning(true);
                let result = if scan { library.sync().await } else { Ok(()) };
                if let Err(e) = result {
                    warn!("library sync failed: {e:#}");
                } else if let Err(e) = library.fetch_art(lidarr.as_ref()).await {
                    warn!("artwork pass stopped: {e:#}");
                } else if let Err(e) = library.complete_art().await {
                    warn!("artwork sizes pass stopped: {e:#}");
                }
                library.set_scanning(false);
            }
        });
    }

    async fn sync(&self) -> anyhow::Result<()> {
        let started = Instant::now();
        let songs = self.walk().await?;
        let count = songs.len();
        let changed = self
            .db(move |conn| {
                if !db::project(conn, songs)? {
                    return Ok(None);
                }
                Ok(Some((db::status(conn)?, db::load_index(conn)?)))
            })
            .await?;
        if let Some((status, index)) = changed {
            *self.inner.index.write().expect("index lock") = index;
            info!("library: {} albums, {count} tracks in {:.1?}", status.albums, started.elapsed());
            self.publish(status);
        } else {
            debug!("library unchanged ({count} tracks, {:.1?})", started.elapsed());
        }
        Ok(())
    }

    /// Walks MPD's database directory by directory: `listallinfo` on a large
    /// library overflows MPD's output buffer.
    async fn walk(&self) -> anyhow::Result<Vec<Song>> {
        let mut songs = Vec::new();
        let mut dirs = vec![String::new()];
        while let Some(dir) = dirs.pop() {
            for entry in self.inner.mpd.lsinfo(&dir).await? {
                match entry {
                    Entry::Directory(path) if !hidden(&path) => dirs.push(path),
                    Entry::Song(song) if !hidden(&song.uri) => songs.push(*song),
                    _ => {}
                }
            }
        }
        Ok(songs)
    }

    async fn fetch_art(&self, lidarr: Option<&Lidarr>) -> anyhow::Result<()> {
        let todo = self.db(|conn| db::art_todo(conn)).await?;
        if todo.is_empty() {
            return Ok(());
        }
        info!("artwork: checking {} albums", todo.len());
        let mut missing = HashMap::new();
        let mut pending = 0;
        for (album_id, uri) in todo {
            let key = match self.picture(&uri).await? {
                Some(bytes) => match self.thumbs(bytes).await {
                    Ok(key) => Some(key),
                    Err(e) => {
                        debug!("unreadable artwork for {uri}: {e:#}");
                        None
                    }
                },
                None => None,
            };
            if key.is_none() {
                missing.insert(uri, album_id.clone());
            }
            // A cover that came, went or changed; one looked at again and found the same is no news.
            if self.record_art(album_id, key).await? {
                pending += 1;
            }
            if pending == ART_BATCH {
                self.bump().await?;
                pending = 0;
            }
        }
        if pending > 0 {
            self.bump().await?;
        } else {
            // No cover changed, but how many albums have none may have.
            let status = self.db(|conn| db::status(conn)).await?;
            self.publish(status);
        }
        if let Some(lidarr) = lidarr.filter(|_| !missing.is_empty()) {
            if let Err(e) = self.recover_art(lidarr, missing).await {
                warn!("Lidarr artwork: {e:#}");
            }
        }
        Ok(())
    }

    /// Match actual files, so editions and namesakes cannot be confused by title.
    async fn recover_art(&self, lidarr: &Lidarr, mut missing: HashMap<String, String>) -> anyhow::Result<()> {
        // Bound network waits without cancelling thumbnail writes or index updates.
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
        let artists = tokio::time::timeout_at(deadline, lidarr.artists()).await??;
        for artist in artists {
            let Some((root, folder)) = artist.path.rsplit_once('/') else { continue };
            if !missing.keys().any(|uri| paths::artist_folder(uri) == folder) {
                continue;
            }
            let files = match tokio::time::timeout_at(deadline, lidarr.artist_files(artist.id)).await? {
                Ok(files) => files,
                Err(e) => {
                    debug!("Lidarr artist files: {e}");
                    continue;
                }
            };
            for file in files {
                let Some(uri) = paths::in_library(root, &file.path) else { continue };
                let Some(id) = missing.remove(&uri) else { continue };
                let key = async {
                    let bytes = tokio::time::timeout_at(deadline, lidarr.album_cover(file.album_id)).await??;
                    self.thumbs(bytes).await
                }
                .await;
                match key {
                    Ok(key) => {
                        if self.record_art(id, Some(key)).await? {
                            self.bump().await?;
                        }
                    }
                    Err(e) => debug!("Lidarr artwork for {uri}: {e:#}"),
                }
            }
        }
        Ok(())
    }

    /// Renders the sizes added since covers were first rendered (1000px, in Virgil 0.8) from
    /// the picture MPD has. Once per run: covers it can't redo are not asked for again.
    async fn complete_art(&self) -> anyhow::Result<()> {
        if self.inner.sizes_completed.load(Ordering::Relaxed) {
            return Ok(());
        }
        let dir = self.inner.art_dir.clone();
        let mut todo = self.db(|conn| db::art_covers(conn)).await?;
        todo.retain(|(_, key)| !art::complete(&dir, key));
        if !todo.is_empty() {
            info!("artwork: adding sizes to {} covers", todo.len());
        }
        for (uri, key) in todo {
            // A cover that has changed since is the next artwork pass's to redo.
            if let Some(bytes) = self.picture(&uri).await?.filter(|bytes| art::key(bytes) == key)
                && let Err(e) = self.thumbs(bytes).await
            {
                debug!("unreadable artwork for {uri}: {e:#}");
            }
        }
        self.inner.sizes_completed.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// The picture MPD has for a song. MPD having none, or refusing, is no picture; only not
    /// reaching MPD is an error.
    async fn picture(&self, uri: &str) -> anyhow::Result<Option<Vec<u8>>> {
        match self.inner.mpd.picture(uri).await {
            Ok(picture) => Ok(picture),
            Err(e) if e.is_connection() => Err(e.into()),
            Err(e) => {
                debug!("no artwork for {uri}: {e}");
                Ok(None)
            }
        }
    }

    async fn thumbs(&self, bytes: Vec<u8>) -> anyhow::Result<String> {
        let dir = self.inner.art_dir.clone();
        tokio::task::spawn_blocking(move || art::make_thumbs(&dir, &bytes)).await?
    }

    /// Stores an album's artwork key; None means "checked, none found". Returns whether that is
    /// another cover than it had.
    async fn record_art(&self, album_id: String, key: Option<String>) -> anyhow::Result<bool> {
        let changed = {
            let mut index = self.inner.index.write().expect("index lock");
            let previous = match &key {
                Some(key) => index.art_of.insert(album_id.clone(), key.clone()),
                // Its cover is gone: the queue mustn't go on showing it.
                None => index.art_of.remove(&album_id),
            };
            previous != key
        };
        let now = unix_now();
        self.db(move |conn| db::set_art(conn, &album_id, key.as_deref(), now)).await?;
        Ok(changed)
    }

    async fn bump(&self) -> anyhow::Result<()> {
        let status = self
            .db(|conn| {
                db::bump_revision(conn)?;
                db::status(conn)
            })
            .await?;
        self.publish(status);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_hidden_files_and_folders() {
        assert!(hidden("BKE018-LP - Abul Mogard/._01. Place of Forever.flac"));
        assert!(hidden("Album/.DS_Store"));
        assert!(hidden("Album/.AppleDouble"));
        assert!(hidden(".Trashes"));
        assert!(hidden("Album/@eaDir"));
        assert!(!hidden("BKE018-LP - Abul Mogard/01. Place of Forever.flac"));
        assert!(!hidden("...And Justice for All"), "an album, not junk");
        assert!(!hidden("Slipknot/.5: The Gray Chapter/01 Prelude 3.0.flac"));
        assert!(!hidden("Artist/Album"));
    }
}
