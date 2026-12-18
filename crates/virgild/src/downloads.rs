//! Album downloads through Lidarr. Virgil asks, follows along and rescans
//! the folder once the music is in (the library is often a network share, which tells MPD
//! nothing).
//!
//! Each download is a little state machine, moved on every few seconds while any is under way and
//! kept in `downloads.json`, so a restart picks up where it was.

use std::future::Future;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, anyhow};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tracing::{info, warn};
use virgil_core::{Download, DownloadRequest, DownloadState, Downloads};
use virgil_fetch::lidarr::{Album, Artist, Lidarr, Placement};
use virgil_fetch::paths;

use crate::config::LidarrConfig;

fn now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

/// What the runner needs from the rest of Virgil; tests stand in for it.
pub trait Host: Sync {
    /// Has MPD rescan a folder of the music directory.
    fn rescan(&self, folder: &str) -> impl Future<Output = anyhow::Result<()>> + Send;
    /// Virgil's album holding a file, once the library has it.
    fn album_of(&self, uri: &str) -> Option<String>;
}

/// How long to wait for things, in seconds.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// For Lidarr to put a search's grab in its queue, or a new grab after a failed one.
    pub grab: u32,
    /// For a Lidarr search command to finish.
    pub command: u32,
    /// For Lidarr to read a new album's tracklist.
    pub tracks: u32,
    /// For the library to show what was rescanned.
    pub library: u32,
    /// For a service to answer again before giving up.
    pub trouble: u32,
}

impl Default for Patience {
    fn default() -> Self {
        Self { grab: 90, command: 10 * 60, tracks: 180, library: 180, trouble: 180 }
    }
}

/// Finished downloads stay listed this long.
const KEEP: u32 = 7 * 24 * 3600;
/// The artist list is read again after this long.
const ARTISTS_TTL: Duration = Duration::from_secs(60);

pub struct Fetcher {
    pub lidarr: Lidarr,
    root: Option<String>,
    patience: Patience,
    /// Lidarr's root folder and the defaults new artists get.
    placement: tokio::sync::Mutex<Option<Placement>>,
    artists: tokio::sync::Mutex<Option<(Instant, Vec<Artist>)>>,
    jobs: Mutex<Vec<Job>>,
    // A worker can still hold a dismissed job until its current round finishes.
    last_id: AtomicU32,
    path: Option<PathBuf>,
    /// Held while downloads are moved on, so two rounds never work on one.
    round: tokio::sync::Mutex<()>,
    pub wake: Notify,
}

/// A download, with where it is in its steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Job {
    public: Download,
    step: Step,
    /// Lidarr's album id, once known.
    album: Option<u32>,
    /// When a service started failing to answer, while it does.
    #[serde(default)]
    trouble: Option<u32>,
    /// Track files Lidarr had of the album before searching: any more, and something came in.
    #[serde(default)]
    files_before: Option<u32>,
    /// For a partial album, an old track already in MPD can't confirm a new import.
    #[serde(default)]
    existing_files: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "camelCase")]
enum Step {
    /// Have Lidarr add the album (and its artist), or watch for it if it has it.
    Add,
    /// Wait for Lidarr to read the tracklist.
    Tracks {
        since: u32,
    },
    /// Start Lidarr's search.
    Search,
    /// Lidarr is searching; wait for the grab to show up in its queue.
    Grab {
        command: u32,
        since: u32,
        ended: Option<u32>,
    },
    /// Follow Lidarr's download until it is imported.
    Queue {
        gone: Option<u32>,
    },
    /// The music is in: rescan its folder.
    Rescan,
    /// Wait for the library to show it.
    Link {
        uri: String,
        since: u32,
        #[serde(default)]
        partial: Option<String>,
    },
    End,
}

/// Whether a step moved on and the next can go right away.
enum Flow {
    Next,
    Wait,
}

impl Fetcher {
    pub fn new(lidarr: &LidarrConfig, path: Option<PathBuf>, patience: Patience) -> anyhow::Result<Self> {
        let jobs = path.as_deref().map(load).unwrap_or_default();
        Ok(Self {
            lidarr: Lidarr::new(&lidarr.url, &lidarr.api_key)?,
            root: lidarr.root.clone(),
            patience,
            placement: tokio::sync::Mutex::default(),
            artists: tokio::sync::Mutex::default(),
            last_id: AtomicU32::new(jobs.iter().map(|j| j.public.id).max().unwrap_or(0)),
            jobs: Mutex::new(jobs),
            path,
            round: tokio::sync::Mutex::default(),
            wake: Notify::new(),
        })
    }

    pub fn downloads(&self) -> Downloads {
        let jobs = self.jobs.lock().expect("jobs lock");
        Downloads { jobs: jobs.iter().rev().map(|j| j.public.clone()).collect() }
    }

    fn active(&self) -> bool {
        self.jobs.lock().expect("jobs lock").iter().any(|j| !j.public.state.finished())
    }

    /// Lidarr's root folder (which is MPD's music directory) and its defaults for new artists.
    pub async fn placement(&self) -> anyhow::Result<Placement> {
        let mut cached = self.placement.lock().await;
        if let Some(placement) = cached.as_ref() {
            return Ok(placement.clone());
        }
        let folders = self.lidarr.root_folders().await?;
        let folder = match &self.root {
            Some(root) => folders.iter().find(|f| f.path.trim_end_matches('/') == root.trim_end_matches('/')),
            None => folders.first(),
        };
        let folder = folder.ok_or_else(|| match &self.root {
            Some(root) => anyhow!("Lidarr has no root folder {root}"),
            None => anyhow!("Lidarr has no root folder"),
        })?;
        let placement = Placement {
            root: folder.path.trim_end_matches('/').to_string(),
            quality_profile: folder.default_quality_profile_id,
            metadata_profile: folder.default_metadata_profile_id,
        };
        *cached = Some(placement.clone());
        Ok(placement)
    }

    /// The artists Lidarr has, read at most once a minute.
    pub async fn artists(&self) -> anyhow::Result<Vec<Artist>> {
        let mut cached = self.artists.lock().await;
        if let Some((_, artists)) = cached.as_ref().filter(|(at, _)| at.elapsed() < ARTISTS_TTL) {
            return Ok(artists.clone());
        }
        let artists = self.lidarr.artists().await?;
        *cached = Some((Instant::now(), artists.clone()));
        Ok(artists)
    }

    /// Forgets the artist list, after Virgil added one.
    pub async fn artists_changed(&self) {
        *self.artists.lock().await = None;
    }

    /// Starts getting an album, or returns the download already doing it.
    pub async fn start(&self, request: &DownloadRequest) -> anyhow::Result<Download> {
        if let Some(job) = self
            .jobs
            .lock()
            .expect("jobs lock")
            .iter()
            .find(|j| j.public.album == request.album && !j.public.state.finished())
        {
            return Ok(job.public.clone());
        }

        let found = self.lidarr.lookup_album(&request.album).await?;
        let found = found.ok_or_else(|| anyhow!("Lidarr doesn't know that album"))?;
        let album: Album = serde_json::from_value(found).context("reading Lidarr's album")?;
        let lidarr_id = (album.id > 0).then_some(album.id);
        let mut job = Job {
            public: Download {
                id: 0,
                album: request.album.clone(),
                title: album.title.clone(),
                artist: album.artist_name().to_string(),
                cover: album.cover(),
                state: DownloadState::Adding,
                progress: None,
                note: None,
                album_id: None,
                started: now(),
                updated: now(),
            },
            step: Step::Add,
            album: lidarr_id,
            trouble: None,
            files_before: None,
            existing_files: Vec::new(),
        };
        let public = {
            let mut jobs = self.jobs.lock().expect("jobs lock");
            // Another caller may have started it during the Lidarr lookups.
            if let Some(active) = jobs.iter().find(|j| j.public.album == request.album && !j.public.state.finished()) {
                return Ok(active.public.clone());
            }
            // The jobs lock serializes all allocations, including the overflow check.
            let last = self.last_id.load(Ordering::Relaxed);
            job.public.id = last.checked_add(1).ok_or_else(|| anyhow!("download ids exhausted"))?;
            self.last_id.store(job.public.id, Ordering::Relaxed);
            prune(&mut jobs);
            // Tried before and done with: this one takes its place.
            jobs.retain(|j| j.public.album != request.album);
            info!("download {}: {} – {}", job.public.id, job.public.artist, job.public.title);
            jobs.push(job.clone());
            self.save(&jobs);
            job.public
        };
        self.wake.notify_one();
        Ok(public)
    }

    /// Starts a finished download over.
    pub fn retry(&self, id: u32) -> Option<Download> {
        let mut jobs = self.jobs.lock().expect("jobs lock");
        let job = jobs.iter_mut().find(|j| j.public.id == id)?;
        if job.public.state.finished() {
            // After import, a failed library update only needs another rescan.
            (job.step, job.public.state) = match job.step {
                Step::Rescan | Step::Link { .. } => (Step::Rescan, DownloadState::Importing),
                _ => (Step::Add, DownloadState::Adding),
            };
            job.public.album_id = None;
            job.public.progress = None;
            job.public.note = None;
            job.trouble = None;
            job.public.updated = now();
        }
        let public = job.public.clone();
        self.save(&jobs);
        drop(jobs);
        self.wake.notify_one();
        Some(public)
    }

    /// Only remove the entry from Virgil. Lidarr continues monitoring the album.
    pub fn dismiss(&self, id: u32) -> bool {
        let mut jobs = self.jobs.lock().expect("jobs lock");
        let Some(at) = jobs.iter().position(|j| j.public.id == id) else { return false };
        jobs.remove(at);
        self.save(&jobs);
        true
    }

    /// Moves every download under way on as far as it goes now. Returns whether any is still
    /// under way.
    pub async fn round(&self, host: &impl Host) -> bool {
        let _round = self.round.lock().await;
        let ids: Vec<u32> = {
            let jobs = self.jobs.lock().expect("jobs lock");
            jobs.iter().filter(|j| !j.public.state.finished()).map(|j| j.public.id).collect()
        };
        for id in ids {
            let Some(mut job) = self.jobs.lock().expect("jobs lock").iter().find(|j| j.public.id == id).cloned() else {
                continue;
            };
            let before = job.clone();
            self.advance(&mut job, host).await;
            // Still waiting where it was: nothing to write (every few seconds, for as long as a
            // download sits in someone's queue).
            if job == before {
                continue;
            }
            if job.public != before.public {
                job.public.updated = now();
            }
            let mut jobs = self.jobs.lock().expect("jobs lock");
            // Dismissed meanwhile: let it go.
            if let Some(slot) = jobs.iter_mut().find(|j| j.public.id == id) {
                *slot = job;
                self.save(&jobs);
            }
        }
        self.active()
    }

    async fn advance(&self, job: &mut Job, host: &impl Host) {
        // Enough steps for any download to go from start to finish in one round.
        for _ in 0..16 {
            match self.step(job, host).await {
                Ok(Flow::Next) => job.trouble = None,
                Ok(Flow::Wait) => {
                    job.trouble = None;
                    return;
                }
                Err(e) => {
                    let since = *job.trouble.get_or_insert(now());
                    let message = format!("{e:#}");
                    if now().saturating_sub(since) >= self.patience.trouble {
                        warn!("download {}: giving up: {message}", job.public.id);
                        fail(job, message);
                    } else {
                        job.public.note = Some(message);
                    }
                    return;
                }
            }
        }
    }

    async fn step(&self, job: &mut Job, host: &impl Host) -> anyhow::Result<Flow> {
        let p = self.patience;
        let t = now();
        let public = &mut job.public;
        match job.step.clone() {
            Step::Add => {
                public.state = DownloadState::Adding;
                if job.album.is_none() {
                    let lookup = self.lidarr.lookup_album(&public.album).await?;
                    let lookup = lookup.ok_or_else(|| anyhow!("Lidarr doesn't know that album"))?;
                    let id = lookup["id"].as_u64().unwrap_or(0) as u32;
                    if id > 0 {
                        job.album = Some(id);
                    } else {
                        let placement = self.placement().await?;
                        let added =
                            self.lidarr.add_album(&virgil_fetch::lidarr::new_album(&lookup, &placement)).await?;
                        info!("download {}: Lidarr added {} – {}", public.id, public.artist, public.title);
                        job.album = Some(added.id);
                        self.artists_changed().await;
                    }
                }
                job.step = Step::Tracks { since: t };
                Ok(Flow::Next)
            }
            Step::Tracks { since } => {
                let album = job.album.context("no album")?;
                let tracks = self.lidarr.tracks(album).await?;
                if tracks.is_empty() {
                    if t.saturating_sub(since) >= p.tracks {
                        fail(job, "Lidarr couldn't read this album's tracklist".into());
                    }
                    return Ok(Flow::Wait);
                }
                job.existing_files = tracks.iter().filter(|t| t.has_file).map(|t| t.track_file_id).collect();
                job.step = Step::Search;
                Ok(Flow::Next)
            }
            Step::Search => {
                let album = job.album.context("no album")?;
                let (have, total, monitored) = self.album_status(album).await?;
                if total > 0 && have >= total {
                    job.existing_files.clear();
                    job.step = Step::Rescan;
                    return Ok(Flow::Next);
                }
                if !monitored {
                    self.lidarr.set_monitored(&[album], true).await?;
                }
                job.files_before = Some(have);
                // Lidarr may still be working on an earlier request, including after a restart.
                if !self.lidarr.queue(&[album]).await?.is_empty() {
                    job.step = Step::Queue { gone: None };
                    return Ok(Flow::Next);
                }
                let command = self.lidarr.search(&[album]).await?;
                public.state = DownloadState::Searching;
                public.note = None;
                job.step = Step::Grab { command: command.id, since: t, ended: None };
                Ok(Flow::Next)
            }
            Step::Grab { command, since, ended } => {
                let album = job.album.context("no album")?;
                if !self.lidarr.queue(&[album]).await?.is_empty() {
                    job.step = Step::Queue { gone: None };
                    return Ok(Flow::Next);
                }
                let ended = match ended {
                    Some(ended) => ended,
                    None => {
                        let status = self.lidarr.command(command).await?;
                        if !status.finished() {
                            if t.saturating_sub(since) >= p.command {
                                fail(job, "Search timed out. Check Lidarr’s activity queue.".into());
                            }
                            return Ok(Flow::Wait);
                        }
                        if !status.succeeded() {
                            let why = status.message.unwrap_or_else(|| "Lidarr's search failed".into());
                            fail(job, why);
                            return Ok(Flow::Wait);
                        }
                        job.step = Step::Grab { command, since, ended: Some(t) };
                        t
                    }
                };
                if self.arrived(album, job.files_before).await? {
                    job.step = Step::Rescan;
                    return Ok(Flow::Next);
                }
                if t.saturating_sub(ended) >= p.grab {
                    job.public.state = DownloadState::NotFound;
                    job.public.note = Some("Lidarr found no release; it keeps looking".into());
                    job.step = Step::End;
                }
                Ok(Flow::Wait)
            }
            Step::Queue { gone } => {
                let album = job.album.context("no album")?;
                let queue = self.lidarr.queue(&[album]).await?;
                // A rejected release can remain in the queue alongside its replacement.
                let Some(item) = queue
                    .iter()
                    .filter(|item| {
                        !matches!(
                            item.tracked_download_state.as_deref(),
                            Some("downloadFailed" | "downloadFailedPending")
                        )
                    })
                    .min_by_key(|item| {
                        matches!(
                            item.tracked_download_state.as_deref(),
                            Some("importBlocked" | "importFailed" | "ignored")
                        )
                    })
                else {
                    if self.arrived(album, job.files_before).await? {
                        job.step = Step::Rescan;
                        return Ok(Flow::Next);
                    }
                    public.progress = None;
                    public.note = None;
                    let gone = gone.unwrap_or(t);
                    // A failed download makes way for another release, which takes a moment to grab.
                    if t.saturating_sub(gone) >= p.grab {
                        public.state = DownloadState::NotFound;
                        public.note = Some("The download fell through; Lidarr keeps looking".into());
                        job.step = Step::End;
                    } else {
                        public.state = DownloadState::Searching;
                        job.step = Step::Queue { gone: Some(gone) };
                    }
                    return Ok(Flow::Wait);
                };
                job.step = Step::Queue { gone: None };
                public.progress = item.progress();
                public.note = None;
                match item.tracked_download_state.as_deref().unwrap_or("downloading") {
                    "imported" => {
                        job.step = Step::Rescan;
                        return Ok(Flow::Next);
                    }
                    "importPending" | "importing" => public.state = DownloadState::Importing,
                    "importBlocked" | "importFailed" | "ignored" => {
                        let problem = item.problem().unwrap_or_else(|| "Lidarr couldn't import this release.".into());
                        fail(job, format!("Review the import in Lidarr’s activity queue. {problem}"));
                    }
                    _ if matches!(item.status.as_str(), "queued" | "paused" | "delay") => {
                        public.state = DownloadState::Waiting;
                    }
                    _ => public.state = DownloadState::Downloading,
                }
                Ok(Flow::Wait)
            }
            Step::Rescan => {
                public.state = DownloadState::Importing;
                public.progress = None;
                let album = job.album.context("no album")?;
                let root = self.placement().await?.root;
                let files = self.lidarr.track_files(&[album]).await?;
                let (have, total, _) = self.album_status(album).await?;
                let partial = (have < total).then(|| format!("Lidarr imported {have} of {total} tracks"));
                let file = files.iter().find(|f| f.album_id == album && !job.existing_files.contains(&f.id));
                let file = file.context("Waiting for the imported file in Lidarr")?;
                let uri = paths::in_library(&root, &file.path)
                    .context("Imported outside Virgil's music folder. Check the Lidarr root folder.")?;
                host.rescan(paths::artist_folder(&uri)).await?;
                public.note = None;
                job.step = Step::Link { uri, since: t, partial };
                Ok(Flow::Wait)
            }
            Step::Link { uri, since, partial } => {
                let Some(album_id) = host.album_of(&uri) else {
                    if t.saturating_sub(since) >= p.library {
                        fail(job, "Lidarr imported it, but MPD hasn't indexed it. Retry to rescan.".into());
                    }
                    return Ok(Flow::Wait);
                };
                public.album_id = Some(album_id);
                public.state = DownloadState::Done;
                public.progress = None;
                public.note = partial;
                info!("download {}: {} – {} is in", public.id, public.artist, public.title);
                job.step = Step::End;
                Ok(Flow::Wait)
            }
            Step::End => Ok(Flow::Wait),
        }
    }

    /// Imported files, expected tracks and whether Lidarr monitors this album.
    async fn album_status(&self, album: u32) -> anyhow::Result<(u32, u32, bool)> {
        let albums = self.lidarr.albums(&[album]).await?;
        let known = albums.iter().find(|a| a.id == album).context("Waiting for the album in Lidarr")?;
        let stats = known.statistics.context("Waiting for Lidarr's track counts")?;
        Ok((stats.track_file_count, stats.track_count, known.monitored))
    }

    /// Music came in: Lidarr has more of the album than before the search, or all of it. A release
    /// can come in short of a track or two, which is still worth rescanning for.
    async fn arrived(&self, album: u32, before: Option<u32>) -> anyhow::Result<bool> {
        let (have, total, _) = self.album_status(album).await?;
        Ok(total > 0 && (have >= total || before.is_some_and(|b| have > b)))
    }

    fn save(&self, jobs: &[Job]) {
        let Some(path) = &self.path else { return };
        let write = || -> std::io::Result<()> {
            let tmp = path.with_extension("json.tmp");
            let mut file =
                std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
            file.write_all(&serde_json::to_vec(jobs).expect("downloads serialize"))?;
            file.sync_all()?;
            std::fs::rename(&tmp, path)
        };
        if let Err(e) = write() {
            warn!("saving {}: {e}", path.display());
        }
    }
}

fn fail(job: &mut Job, why: String) {
    job.public.state = DownloadState::Failed;
    job.public.progress = None;
    job.public.note = Some(why);
    if !matches!(job.step, Step::Rescan | Step::Link { .. }) {
        job.step = Step::End;
    }
}

// Skip legacy songs before decoding steps, including songs at shared steps like Rescan.
fn album_jobs(bytes: &[u8]) -> serde_json::Result<Vec<Job>> {
    let saved: Vec<serde_json::Value> = serde_json::from_slice(bytes)?;
    saved
        .into_iter()
        .filter(|j| j["public"]["kind"] != "song" && j["public"]["track"].is_null())
        .map(serde_json::from_value)
        .collect()
}

fn load(path: &std::path::Path) -> Vec<Job> {
    let mut jobs: Vec<Job> = match std::fs::read(path) {
        Ok(bytes) => album_jobs(&bytes).unwrap_or_else(|e| {
            warn!("{}: {e}; starting the download list afresh", path.display());
            Vec::new()
        }),
        Err(_) => Vec::new(),
    };
    prune(&mut jobs);
    jobs
}

/// Forgets downloads finished more than a week ago.
fn prune(jobs: &mut Vec<Job>) {
    let t = now();
    jobs.retain(|j| !j.public.state.finished() || t.saturating_sub(j.public.updated) < KEEP);
}

/// Moves downloads on: every few seconds while any is under way, else when one starts.
pub async fn run(app: crate::app::App) {
    let Some(fetcher) = app.fetch.as_ref() else { return };
    app.set_downloads(fetcher.downloads());
    loop {
        let busy = fetcher.round(&app).await;
        app.set_downloads(fetcher.downloads());
        if busy {
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(3)) => {}
                () = fetcher.wake.notified() => {}
            }
        } else {
            fetcher.wake.notified().await;
        }
    }
}

impl Host for crate::app::App {
    async fn rescan(&self, folder: &str) -> anyhow::Result<()> {
        self.mpd.update_path(folder).await.map_err(|e| anyhow!("rescanning {folder}: {e}"))
    }

    fn album_of(&self, uri: &str) -> Option<String> {
        self.library.lookup(uri).map(|(album, _)| album)
    }
}

#[cfg(test)]
mod tests;
