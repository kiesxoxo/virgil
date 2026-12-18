//! Downloads against a stand-in for Lidarr.

use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};

use super::*;
use crate::config::LidarrConfig;

const ALBUM: &str = "0cabe2ec-43d7-49dc-bb91-5a3bd1eb2a7a";
const IN_LIBRARY: &str = "/data/Music/Emptyset/Emptyset (2009)/01 Flint.flac";

/// What the stand-ins have, and what they were asked.
#[derive(Default)]
struct Fake {
    pause: Option<Arc<tokio::sync::Notify>>,
    /// Lidarr has the album (id 158).
    has_album: bool,
    /// Lidarr has every track's file.
    complete: bool,
    /// Lidarr has the first song's file.
    song_in: bool,
    hide_files: bool,
    command_running: bool,
    queue: Vec<Value>,
    added: Vec<Value>,
    monitored: Vec<Value>,
    commands: Vec<Value>,
}

type Shared = Arc<Mutex<Fake>>;

fn album_json(fake: &Fake) -> Value {
    json!({
        "id": if fake.has_album { 158 } else { 0 },
        "title": "Emptyset",
        "foreignAlbumId": ALBUM,
        "albumType": "Album",
        "releaseDate": "2009-10-26T00:00:00Z",
        "monitored": !fake.monitored.is_empty(),
        "artistId": 1,
        "artist": { "id": 1, "artistName": "Emptyset", "foreignArtistId": "050092ae", "path": "/data/Music/Emptyset" },
        "remoteCover": "https://images.lidarr.audio/cover.jpg",
        "statistics": { "trackFileCount": if fake.complete { 2 } else { u32::from(fake.song_in) }, "trackCount": if fake.complete || !fake.monitored.is_empty() { 2 } else { u32::from(fake.song_in) }, "totalTrackCount": 2 },
    })
}

fn lidarr(fake: Shared) -> Router {
    Router::new()
        .route(
            "/api/v1/rootfolder",
            get(|| async {
                Json(json!([{ "id": 1, "path": "/data/Music", "defaultQualityProfileId": 2, "defaultMetadataProfileId": 1 }]))
            }),
        )
        .route("/api/v1/artist/lookup", get(|| async { Json(json!([])) }))
        .route("/api/v1/album/lookup", get(|State(f): State<Shared>| async move { Json(json!([album_json(&f.lock().unwrap())])) }))
        .route(
            "/api/v1/album",
            get(|State(f): State<Shared>| async move { Json(json!([album_json(&f.lock().unwrap())])) }).post(
                |State(f): State<Shared>, Json(body): Json<Value>| async move {
                    let mut f = f.lock().unwrap();
                    f.added.push(body);
                    f.has_album = true;
                    (StatusCode::CREATED, Json(album_json(&f)))
                },
            ),
        )
        .route("/api/v1/album/{id}", get(|State(f): State<Shared>| async move { Json(album_json(&f.lock().unwrap())) }))
        .route(
            "/api/v1/album/monitor",
            axum::routing::put(|State(f): State<Shared>, Json(body): Json<Value>| async move {
                let pause = {
                    let mut f = f.lock().unwrap();
                    f.monitored.push(body);
                    f.pause.clone()
                };
                if let Some(p) = pause {
                    p.notified().await;
                }
                StatusCode::ACCEPTED
            }),
        )
        .route(
            "/api/v1/track",
            get(|State(f): State<Shared>| async move {
                let f = f.lock().unwrap();
                let first = f.complete || f.song_in;
                Json(json!([
                    { "id": 1001, "albumId": 158, "title": "Flint", "trackNumber": "1", "absoluteTrackNumber": 1,
                      "mediumNumber": 1, "duration": 169000, "hasFile": first, "trackFileId": if first { 77 } else { 0 } },
                    { "id": 1002, "albumId": 158, "title": "Flame", "trackNumber": "2", "absoluteTrackNumber": 2,
                      "mediumNumber": 1, "duration": 134000, "hasFile": f.complete, "trackFileId": if f.complete { 78 } else { 0 } },
                ]))
            }),
        )
        .route(
            "/api/v1/trackfile",
            get(|State(f): State<Shared>| async move {
                let f = f.lock().unwrap();
                let mut files = Vec::new();
                if !f.hide_files && (f.complete || f.song_in) {
                    files.push(json!({ "id": 77, "albumId": 158, "path": IN_LIBRARY }));
                }
                if !f.hide_files && f.complete {
                    files.push(json!({ "id": 78, "albumId": 158, "path": IN_LIBRARY.replace("01 Flint", "02 Flame") }));
                }
                Json(json!(files))
            }),
        )
        .route(
            "/api/v1/command",
            post(|State(f): State<Shared>, Json(body): Json<Value>| async move {
                let mut f = f.lock().unwrap();
                f.commands.push(body.clone());
                (StatusCode::CREATED, Json(json!({ "id": f.commands.len(), "name": body["name"], "status": "queued" })))
            }),
        )
        .route(
            "/api/v1/command/{id}",
            get(|State(f): State<Shared>, Path(id): Path<u32>| async move {
                if f.lock().unwrap().command_running {
                    return Json(json!({ "id": id, "name": "x", "status": "started" }));
                }
                Json(json!({ "id": id, "name": "x", "status": "completed", "result": "successful" }))
            }),
        )
        .route("/api/v1/queue/details", get(|State(f): State<Shared>| async move { Json(json!(f.lock().unwrap().queue)) }))
        .with_state(fake)
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

/// Virgil's side: MPD rescans, and the library has an album once its folder was rescanned.
#[derive(Default)]
struct Library {
    rescanned: Mutex<Vec<String>>,
    offline: bool,
}

impl Host for Library {
    async fn rescan(&self, folder: &str) -> anyhow::Result<()> {
        self.rescanned.lock().unwrap().push(folder.to_string());
        Ok(())
    }

    fn album_of(&self, uri: &str) -> Option<String> {
        if self.offline {
            return None;
        }
        let rescanned = self.rescanned.lock().unwrap();
        (rescanned.iter().any(|f| uri.starts_with(&format!("{f}/")))).then(|| "a1b2".to_string())
    }
}

async fn fetcher(fake: &Shared, patience: Patience) -> Fetcher {
    let lidarr = LidarrConfig { url: serve(lidarr(fake.clone())).await, api_key: "k".into(), root: None };
    Fetcher::new(&lidarr, None, patience).unwrap()
}

fn only(fetcher: &Fetcher) -> Download {
    let downloads = fetcher.downloads();
    assert_eq!(downloads.jobs.len(), 1);
    downloads.jobs[0].clone()
}

#[tokio::test]
async fn gets_an_album_through_lidarr() {
    let fake = Shared::default();
    let fetcher = fetcher(&fake, Patience::default()).await;
    let library = Library::default();

    let started = fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    assert_eq!((started.state, started.title.as_str()), (DownloadState::Adding, "Emptyset"));
    // Saved jobs from earlier versions include an optional requester ID.
    let job = fetcher.jobs.lock().unwrap()[0].clone();
    let mut saved = serde_json::to_value(&job).unwrap();
    saved["public"]["by"] = json!("legacy");
    saved.as_object_mut().unwrap().remove("existing_files");
    saved["public"]["kind"] = json!("album");
    saved["public"]["track"] = Value::Null;
    let mut song = saved.clone();
    song["public"]["kind"] = json!("song");
    song["public"]["track"] = json!(1001);
    let mut transfer = song.clone();
    transfer["step"] = json!({"step":"transfer"});
    let bytes = serde_json::to_vec(&[transfer, saved, song]).unwrap();
    assert_eq!(album_jobs(&bytes).unwrap(), [job]);

    // Asking again gets the same download.
    let again = fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    assert_eq!(again.id, started.id);

    // Ignore a different album. Lidarr grabs ours after the search.
    fake.lock().unwrap().queue = vec![json!({"id": 8, "albumId": 999, "trackedDownloadState": "importFailed"})];
    assert!(fetcher.round(&library).await);
    assert_eq!(only(&fetcher).state, DownloadState::Searching);
    fake.lock().unwrap().queue = vec![json!({ "id": 3, "albumId": 158, "size": 400.0, "sizeleft": 100.0,
                                              "status": "downloading", "trackedDownloadState": "downloading" })];
    assert!(fetcher.round(&library).await);
    let download = only(&fetcher);
    assert_eq!((download.state, download.progress), (DownloadState::Downloading, Some(0.75)));
    {
        let fake = fake.lock().unwrap();
        assert_eq!(fake.added.len(), 1, "Lidarr adds the album");
        assert_eq!(fake.added[0]["monitored"], json!(true));
        assert_eq!(fake.added[0]["addOptions"]["searchForNewAlbum"], json!(false), "Virgil starts the search itself");
        assert_eq!(fake.commands, [json!({ "name": "AlbumSearch", "albumIds": [158] })]);
    }

    // Imported: Virgil rescans the artist's folder, and links the album once the library has it.
    {
        let mut fake = fake.lock().unwrap();
        fake.queue.clear();
        fake.complete = true;
    }
    fetcher.round(&library).await;
    assert_eq!(*library.rescanned.lock().unwrap(), ["Emptyset"]);
    assert!(!fetcher.round(&library).await, "nothing left under way");
    let download = only(&fetcher);
    assert_eq!((download.state, download.album_id.as_deref()), (DownloadState::Done, Some("a1b2")));
}

#[tokio::test]
async fn an_album_that_comes_in_short_is_still_in() {
    let fake = Shared::default();
    fake.lock().unwrap().has_album = true;
    let fetcher = fetcher(&fake, Patience::default()).await;
    let library = Library::default();

    fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    fake.lock().unwrap().queue = vec![json!({ "id": 3, "albumId": 158, "size": 400.0, "sizeleft": 0.0,
                                              "status": "completed", "trackedDownloadState": "importing" })];
    fetcher.round(&library).await;
    assert_eq!(only(&fetcher).state, DownloadState::Importing);
    assert!(fake.lock().unwrap().commands.is_empty(), "follow the existing grab");

    // The release Lidarr found lacked a track: one of two came in.
    {
        let mut fake = fake.lock().unwrap();
        fake.queue.clear();
        fake.song_in = true;
    }
    fetcher.round(&library).await;
    assert_eq!(*library.rescanned.lock().unwrap(), ["Emptyset"], "rescanned all the same");
    fetcher.round(&library).await;
    assert_eq!(only(&fetcher).state, DownloadState::Done);
    assert!(only(&fetcher).note.unwrap().contains("1 of 2"));
}

#[tokio::test]
async fn an_album_nobody_has_stays_wanted() {
    let fake = Shared::default();
    fake.lock().unwrap().has_album = true;
    let fetcher = fetcher(&fake, Patience { grab: 0, ..Patience::default() }).await;
    let library = Library::default();

    fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    fetcher.round(&library).await;
    let download = only(&fetcher);
    assert_eq!(download.state, DownloadState::NotFound);
    let fake = fake.lock().unwrap();
    assert!(fake.added.is_empty(), "Lidarr had it already");
    assert_eq!(fake.monitored, [json!({ "albumIds": [158], "monitored": true })], "and keeps looking out for it");

    // Tried again, it starts over.
    drop(fake);
    let retried = fetcher.retry(download.id).unwrap();
    assert_eq!(retried.state, DownloadState::Adding);
}

#[tokio::test]
async fn dismissed_worker_cannot_overwrite_a_new_download() {
    let fake = Shared::default();
    let pause = Arc::new(tokio::sync::Notify::new());
    fake.lock().unwrap().has_album = true;
    fake.lock().unwrap().pause = Some(pause.clone());
    let f = fetcher(&fake, Patience::default()).await;
    let a = f.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    let lib = Library::default();
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(f.round(&lib), async {
            while fake.lock().unwrap().monitored.is_empty() {
                tokio::task::yield_now().await;
            }
            f.dismiss(a.id);
            f.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
            pause.notify_one();
        });
    })
    .await
    .unwrap();
    assert_ne!(only(&f).id, a.id);
    assert_eq!(only(&f).state, DownloadState::Adding);
}

#[tokio::test]
async fn rejected_release_needs_review_then_retry_finds_the_manual_import() {
    let fake = Shared::default();
    let problem = "Album match is not close enough: 62.6 % vs 80 % [album id, tracks]";
    fake.lock().unwrap().queue = vec![json!({
        "id": 3, "albumId": 158, "status": "completed", "trackedDownloadState": "importFailed",
        "statusMessages": [
            {"title": "Missing tracks", "messages": []},
            {"title": "01.flac", "messages": [problem]}, {"title": "02.flac", "messages": [problem]}
        ]
    })];
    let fetcher = fetcher(&fake, Patience::default()).await;
    let library = Library::default();
    let job = fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    assert!(!fetcher.round(&library).await);
    let failed = only(&fetcher);
    assert_eq!(failed.state, DownloadState::Failed);
    let note = failed.note.unwrap();
    assert!(note.contains("Lidarr"));
    assert_eq!(note.matches(problem).count(), 1);
    fake.lock().unwrap().complete = true;
    let monitored = fake.lock().unwrap().monitored.len();
    fetcher.retry(job.id).unwrap();
    assert!(fetcher.round(&library).await);
    assert!(!fetcher.round(&library).await);
    assert_eq!(only(&fetcher).state, DownloadState::Done);
    assert!(fake.lock().unwrap().commands.is_empty());
    assert_eq!(fake.lock().unwrap().monitored.len(), monitored, "rescanning leaves monitoring alone");
}

#[tokio::test]
async fn waits_for_files_then_retries_just_the_rescan_if_mpd_did_not_index_them() {
    let fake = Shared::default();
    let fetcher = fetcher(&fake, Patience { library: 0, ..Patience::default() }).await;
    let mut library = Library { offline: true, ..Library::default() };
    let job = fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    fetcher.round(&library).await;
    fake.lock().unwrap().complete = true;
    fake.lock().unwrap().hide_files = true;
    assert!(fetcher.round(&library).await);
    assert_eq!(only(&fetcher).state, DownloadState::Importing);
    assert!(library.rescanned.lock().unwrap().is_empty());
    fake.lock().unwrap().hide_files = false;
    assert!(fetcher.round(&library).await);
    assert!(!fetcher.round(&library).await);
    assert_eq!(only(&fetcher).state, DownloadState::Failed);
    assert!(only(&fetcher).note.unwrap().contains("MPD"));

    library.offline = false;
    fetcher.retry(job.id).unwrap();
    assert!(fetcher.round(&library).await);
    assert!(!fetcher.round(&library).await);
    assert_eq!(only(&fetcher).state, DownloadState::Done);
    assert_eq!(fake.lock().unwrap().commands.len(), 1);
    assert_eq!(library.rescanned.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn stalled_lidarr_search_stops_waiting() {
    let fake = Shared::default();
    fake.lock().unwrap().command_running = true;
    let fetcher = fetcher(&fake, Patience { command: 0, ..Patience::default() }).await;
    fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    assert!(!fetcher.round(&Library::default()).await);
    assert_eq!(only(&fetcher).state, DownloadState::Failed);
}

#[test]
fn rejects_single_song_requests() {
    assert!(serde_json::from_value::<DownloadRequest>(json!({"album": ALBUM, "track": 1001})).is_err());
    assert!(serde_json::from_value::<DownloadRequest>(json!({"album": ALBUM})).is_ok());
}

#[tokio::test]
async fn an_existing_track_cannot_confirm_the_new_tracks_are_indexed() {
    let fake = Shared::default();
    fake.lock().unwrap().has_album = true;
    fake.lock().unwrap().song_in = true;
    let fetcher = fetcher(&fake, Patience::default()).await;
    let library = Library::default();
    fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    fetcher.round(&library).await;
    fake.lock().unwrap().complete = true;
    fetcher.round(&library).await;
    let jobs = fetcher.jobs.lock().unwrap();
    let Step::Link { uri, .. } = &jobs[0].step else { panic!("expected to be waiting for MPD") };
    assert!(uri.ends_with("02 Flame.flac"));
}

#[tokio::test]
async fn unmonitored_partial_album_is_searched_and_shown_as_incomplete() {
    let fake = Shared::default();
    fake.lock().unwrap().has_album = true;
    fake.lock().unwrap().song_in = true;
    let fetcher = fetcher(&fake, Patience::default()).await;
    let library = Library::default();
    let results = crate::catalog::search(&fetcher, &library, "Emptyset").await.unwrap();
    assert_eq!((results.albums[0].have, results.albums[0].total), (1, 2));
    fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    fetcher.round(&library).await;
    assert_eq!(fake.lock().unwrap().monitored.len(), 1);
    assert_eq!(fake.lock().unwrap().commands.len(), 1);
    assert_eq!(only(&fetcher).state, DownloadState::Searching);
}

#[tokio::test]
async fn failed_downloads_do_not_suppress_a_fresh_search() {
    let fake = Shared::default();
    fake.lock().unwrap().has_album = true;
    fake.lock().unwrap().command_running = true;
    fake.lock().unwrap().queue = vec![
        json!({"id":1,"albumId":158,"trackedDownloadState":"downloadFailed"}),
        json!({"id":2,"albumId":158,"trackedDownloadState":"downloadFailedPending"}),
    ];
    let fetcher = fetcher(&fake, Patience { grab: 0, ..Patience::default() }).await;
    let library = Library::default();
    fetcher.start(&DownloadRequest { album: ALBUM.into() }).await.unwrap();
    fetcher.round(&library).await;
    assert_eq!(fake.lock().unwrap().commands.len(), 1);
    assert_eq!(only(&fetcher).state, DownloadState::Searching);
    fake.lock().unwrap().queue.push(json!({"id":3,"albumId":158,"trackedDownloadState":"downloading"}));
    fetcher.round(&library).await;
    assert_eq!(only(&fetcher).state, DownloadState::Downloading);
}
