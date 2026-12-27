use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use tower::ServiceBuilder;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;
use virgil_core::{
    AddRequest, Added, AlbumDetail, ArtistCatalog, CatalogAlbum, CatalogResults, Download, DownloadRequest, Downloads,
    LibraryStatus, ModesRequest, MoveRequest, PlayState, Queue, Radio, SearchResults, SeekRequest, ServerEvent,
};

use crate::app::App;
use crate::downloads::Fetcher;
use crate::{catalog, web, ws};

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    pub fn not_found(message: impl Into<String>) -> Self {
        Self { status: StatusCode::NOT_FOUND, message: message.into() }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self { status: StatusCode::BAD_REQUEST, message: message.into() }
    }

    /// A service Virgil relies on (NTS, Lidarr) didn't answer, or said no.
    pub fn upstream(e: anyhow::Error) -> Self {
        Self { status: StatusCode::BAD_GATEWAY, message: format!("{e:#}") }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(serde_json::json!({ "error": self.message }))).into_response()
    }
}

impl From<virgil_engine_mpd::Error> for ApiError {
    fn from(e: virgil_engine_mpd::Error) -> Self {
        // An ACK is MPD refusing the request; anything else means MPD is unreachable.
        let status = if e.is_connection() { StatusCode::BAD_GATEWAY } else { StatusCode::CONFLICT };
        Self { status, message: e.to_string() }
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        Self { status: StatusCode::INTERNAL_SERVER_ERROR, message: format!("{e:#}") }
    }
}

pub type ApiResult<T = StatusCode> = Result<T, ApiError>;

const DONE: StatusCode = StatusCode::NO_CONTENT;

pub fn router(app: App) -> Router {
    // Covers never change under a URL (it names a hash of the picture), but one that isn't there
    // yet may be soon (a size being added): only what was found is cached for good.
    let art = ServiceBuilder::new()
        .layer(SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, |res: &Response<_>| {
            res.status().is_success().then(|| HeaderValue::from_static("public, max-age=31536000, immutable"))
        }))
        .service(ServeDir::new(app.library.art_dir()));

    Router::new()
        .route("/api/airplay/art/{name}", get(crate::airplay::art))
        .route("/api/airplay/{action}", post(crate::airplay::control))
        .route("/api/state", get(state))
        .route("/api/ws", get(ws::upgrade))
        .route("/api/player/play", post(play))
        .route("/api/player/pause", post(pause))
        .route("/api/player/toggle", post(toggle))
        .route("/api/player/stop", post(stop))
        .route("/api/player/next", post(next))
        .route("/api/player/previous", post(previous))
        .route("/api/player/seek", post(seek))
        .route("/api/player/modes", post(modes))
        .route("/api/queue", get(queue).post(add).delete(clear))
        .route("/api/queue/{id}", delete(remove))
        .route("/api/queue/{id}/play", post(play_item))
        .route("/api/queue/{id}/move", post(move_item))
        .route("/api/library", get(library))
        .route("/api/library/albums", get(albums))
        .route("/api/library/albums/{id}", get(album))
        .route("/api/library/search", get(search))
        .route("/api/library/albums/{id}/missing", get(missing))
        .route("/api/library/rescan", post(rescan))
        .route("/api/catalog/search", get(catalog_search))
        .route("/api/catalog/artist", get(catalog_artist))
        .route("/api/catalog/artists/{id}", get(catalog_artist_albums).post(follow_artist))
        .route("/api/catalog/albums/{id}", get(catalog_album))
        .route("/api/downloads", get(downloads).post(download))
        .route("/api/downloads/{id}", delete(dismiss_download))
        .route("/api/downloads/{id}/retry", post(retry_download))
        .route("/api/radio", get(radio))
        .route("/api/radio/{id}/play", post(play_station))
        .route("/api/radio/{id}/aac", get(aac_stream))
        .route("/api/outputs/{id}/select", post(select_output))
        .route("/api/speakers/{id}/deselect", post(deselect_speaker))
        .route("/api/speakers/{id}/pair", post(pair_room))
        .route("/api/speakers/{id}/hidden", post(hide_room))
        .route("/api/speakers/{id}/select", post(select_speaker))
        .route("/api/speakers/{id}/volume/{volume}", post(speaker_volume))
        .route("/api/restart", post(restart))
        .route("/api/sources/{name}/acquire", post(acquire))
        .route("/api/sources/{name}/release", post(release))
        .route("/api/homekit/reset", post(homekit_reset))
        .nest_service("/art", art)
        .fallback(web::serve)
        .layer(CompressionLayer::new())
        .with_state(app)
}

async fn state(State(app): State<App>) -> Json<ServerEvent> {
    Json(app.hello_live().await)
}

async fn play(State(app): State<App>) -> ApiResult {
    app.play().await?;
    Ok(DONE)
}

async fn pause(State(app): State<App>) -> ApiResult {
    app.pause_local().await?;
    Ok(DONE)
}

async fn toggle(State(app): State<App>) -> ApiResult {
    if app.player().state == PlayState::Play {
        app.pause_local().await?;
    } else {
        app.play().await?;
    }
    Ok(DONE)
}

async fn stop(State(app): State<App>) -> ApiResult {
    app.mpd.stop().await?;
    Ok(DONE)
}

async fn next(State(app): State<App>) -> ApiResult {
    app.mpd.next().await?;
    Ok(DONE)
}

async fn previous(State(app): State<App>) -> ApiResult {
    app.mpd.previous().await?;
    Ok(DONE)
}

async fn seek(State(app): State<App>, Json(req): Json<SeekRequest>) -> ApiResult {
    app.mpd.seek(req.seconds).await?;
    Ok(DONE)
}

async fn modes(State(app): State<App>, Json(req): Json<ModesRequest>) -> ApiResult {
    app.mpd.set_modes(&req).await?;
    Ok(DONE)
}

async fn queue(State(app): State<App>) -> Json<Queue> {
    Json(app.queue())
}

async fn add(State(app): State<App>, Json(req): Json<AddRequest>) -> ApiResult<Json<Added>> {
    let mut uris = req.uris;
    let albums: Vec<_> = req.album.into_iter().chain(req.albums.unwrap_or_default()).collect();
    if !albums.is_empty() {
        let tracks = app.library.batch_album_uris(albums).await?.ok_or_else(|| ApiError::not_found("no such album"))?;
        uris.extend(tracks);
    }
    if uris.is_empty() {
        return Err(ApiError::bad_request("nothing to add"));
    }
    // To MPD an empty URI is the root directory: the whole library.
    if uris.iter().any(|uri| uri.trim().is_empty()) {
        return Err(ApiError::bad_request("empty URI"));
    }
    let start = match req.start_index {
        Some(i) if (i as usize) < uris.len() => i as usize,
        Some(_) => return Err(ApiError::bad_request("startIndex outside added songs")),
        None => req.start.and_then(|start| uris.iter().position(|uri| *uri == start)).unwrap_or(0),
    };
    let added = app.add(&uris, req.mode, req.play, start, req.estimate.unwrap_or(true)).await?;
    Ok(Json(added))
}

/// Clears the queue but lets the current song finish.
async fn clear(State(app): State<App>) -> ApiResult {
    app.clear().await?;
    Ok(DONE)
}

async fn remove(State(app): State<App>, Path(id): Path<u32>) -> ApiResult {
    app.remove(id).await?;
    Ok(DONE)
}

async fn play_item(State(app): State<App>, Path(id): Path<u32>) -> ApiResult {
    app.claim_local().await;
    app.mpd.play_id(id).await?;
    Ok(DONE)
}

async fn move_item(State(app): State<App>, Path(id): Path<u32>, Json(req): Json<MoveRequest>) -> ApiResult {
    app.move_item(id, req.to).await?;
    Ok(DONE)
}

async fn library(State(app): State<App>) -> Json<LibraryStatus> {
    Json(app.library.status())
}

/// Whether `If-None-Match` names `etag`. Compared weakly, as the header is: a proxy that
/// compresses the list sends the tag back as `W/"7"`, and a cache may send several.
fn etag_matches(if_none_match: &HeaderValue, etag: &str) -> bool {
    if_none_match.to_str().is_ok_and(|tags| {
        tags.split(',').map(str::trim).any(|tag| tag == "*" || tag.strip_prefix("W/").unwrap_or(tag) == etag)
    })
}

/// The whole album list in one response; the client filters and sorts locally.
/// The library revision is the ETag, so unchanged libraries cost a 304.
async fn albums(State(app): State<App>, headers: HeaderMap) -> ApiResult<Response> {
    let etag = format!("\"{}\"", app.library.status().revision);
    if headers.get(header::IF_NONE_MATCH).is_some_and(|v| etag_matches(v, &etag)) {
        return Ok((StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response());
    }
    let albums = app.library.albums().await?;
    Ok(([(header::ETAG, etag), (header::CACHE_CONTROL, "no-cache".into())], Json(albums)).into_response())
}

async fn album(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Json<AlbumDetail>> {
    app.library.album(id).await?.map(Json).ok_or_else(|| ApiError::not_found("no such album"))
}

#[derive(Deserialize)]
struct SearchParams {
    q: String,
}

async fn search(State(app): State<App>, Query(params): Query<SearchParams>) -> ApiResult<Json<SearchResults>> {
    Ok(Json(app.library.search(params.q).await?))
}

async fn rescan(State(app): State<App>) -> ApiResult {
    app.mpd.update().await?;
    Ok(StatusCode::ACCEPTED)
}

fn fetcher(app: &App) -> ApiResult<&Fetcher> {
    app.fetch.as_ref().ok_or_else(|| ApiError::not_found("Virgil isn't set up to download music (it needs Lidarr)"))
}

/// Artists and albums in Lidarr's catalogue, for music the library doesn't have.
async fn catalog_search(State(app): State<App>, Query(params): Query<SearchParams>) -> ApiResult<Json<CatalogResults>> {
    let fetcher = fetcher(&app)?;
    if params.q.trim().chars().count() < 2 {
        return Err(ApiError::bad_request("Type a little more"));
    }
    catalog::search(fetcher, &app, params.q.trim()).await.map(Json).map_err(ApiError::upstream)
}

#[derive(Deserialize)]
struct ArtistParams {
    name: String,
}

/// The albums Lidarr has of an artist that the library has none of.
async fn catalog_artist(State(app): State<App>, Query(params): Query<ArtistParams>) -> ApiResult<Json<ArtistCatalog>> {
    let fetcher = fetcher(&app)?;
    // The artist's folder in the music directory, from one of their albums here.
    let uri = app.library.artist_uri(params.name.clone()).await?;
    let folder = uri.as_deref().map(virgil_fetch::paths::artist_folder);
    catalog::artist(fetcher, &params.name, folder).await.map(Json).map_err(ApiError::upstream)
}

/// Every album Lidarr has of an artist (MusicBrainz id); nothing while Lidarr doesn't follow them.
async fn catalog_artist_albums(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Json<ArtistCatalog>> {
    catalog::discography(fetcher(&app)?, &app, &id, false).await.map(Json).map_err(ApiError::upstream)
}

/// The same, having Lidarr follow the artist (wanting nothing) to list their albums.
async fn follow_artist(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Json<ArtistCatalog>> {
    catalog::discography(fetcher(&app)?, &app, &id, true).await.map(Json).map_err(ApiError::upstream)
}

/// An album from Lidarr's catalogue, with its tracks once Lidarr has it.
async fn catalog_album(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Json<CatalogAlbum>> {
    catalog::album(fetcher(&app)?, &app, &id).await.map(Json).map_err(ApiError::upstream)
}

/// One of Virgil's albums as Lidarr has it: every track, and which are missing.
async fn missing(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Json<CatalogAlbum>> {
    let fetcher = fetcher(&app)?;
    let uri =
        app.library.album_uris(id).await?.into_iter().next().ok_or_else(|| ApiError::not_found("no such album"))?;
    let album = catalog::album_of(fetcher, &app, &uri).await.map_err(ApiError::upstream)?;
    album.map(Json).ok_or_else(|| ApiError::not_found("Lidarr doesn't have this album"))
}

async fn downloads(State(app): State<App>) -> ApiResult<Json<Downloads>> {
    Ok(Json(fetcher(&app)?.downloads()))
}

/// Starts getting a whole album. Anyone may: the library only grows.
async fn download(State(app): State<App>, Json(req): Json<DownloadRequest>) -> ApiResult<(StatusCode, Json<Download>)> {
    let fetcher = fetcher(&app)?;
    let started = fetcher.start(&req).await.map_err(ApiError::upstream)?;
    app.set_downloads(fetcher.downloads());
    Ok((StatusCode::ACCEPTED, Json(started)))
}

async fn retry_download(State(app): State<App>, Path(id): Path<u32>) -> ApiResult<Json<Download>> {
    let fetcher = fetcher(&app)?;
    let download = fetcher.retry(id).ok_or_else(|| ApiError::not_found("no such download"))?;
    app.set_downloads(fetcher.downloads());
    Ok(Json(download))
}

/// Takes a download off the list.
async fn dismiss_download(State(app): State<App>, Path(id): Path<u32>) -> ApiResult {
    let fetcher = fetcher(&app)?;
    if !fetcher.dismiss(id) {
        return Err(ApiError::not_found("no such download"));
    }
    app.set_downloads(fetcher.downloads());
    Ok(DONE)
}

/// NTS's live channels, with the shows on air, and its Infinite Mixtapes.
async fn radio(State(app): State<App>) -> ApiResult<Json<Radio>> {
    app.radio.radio().await.map(Json).map_err(ApiError::upstream)
}

async fn play_station(State(app): State<App>, Path(id): Path<String>) -> ApiResult {
    let station = app.radio.station(&id).await.map_err(ApiError::upstream)?;
    let station = station.ok_or_else(|| ApiError::not_found("no such station"))?;
    // AAC when there is any (the mixtapes), through this server's relay; else MP3.
    let uri = match station.stream_aac {
        Some(_) => format!("http://127.0.0.1:{}/api/radio/{}/aac", app.config.listen.port(), station.id),
        None => station.stream,
    };
    app.play_stream(&uri).await?;
    Ok(DONE)
}

/// A station's AAC stream for MPD: NTS serves it as HLS, which MPD can't
/// play, so its chunks are joined into one ADTS stream here.
async fn aac_stream(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Response> {
    let station = app.radio.station(&id).await.map_err(ApiError::upstream)?;
    let Some(playlist) = station.and_then(|s| s.stream_aac) else {
        return Err(ApiError::not_found("no AAC stream for this station"));
    };
    let chunks = app.radio.relay_aac(&playlist);
    let body = Body::from_stream(futures_util::stream::unfold(chunks, |mut chunks| async move {
        let chunk = chunks.recv().await?;
        Some((Ok::<_, std::convert::Infallible>(Bytes::from(chunk)), chunks))
    }));
    Ok(([(header::CONTENT_TYPE, "audio/aac"), (header::CACHE_CONTROL, "no-store")], body).into_response())
}

#[derive(Deserialize)]
struct PairRoom {
    pin: Option<String>,
}

async fn pair_room(State(app): State<App>, Path(id): Path<u64>, Json(request): Json<PairRoom>) -> ApiResult {
    if let Some(pin) = request.pin.as_deref() {
        if pin.len() != 4 || !pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ApiError::bad_request("Enter a four-digit AirPlay code"));
        }
    }
    app.pair_room(id, request.pin.as_deref()).await?;
    Ok(DONE)
}

async fn hide_room(State(app): State<App>, Path(id): Path<u64>, Json(hidden): Json<bool>) -> ApiResult {
    app.hide_room(id, hidden).await?;
    Ok(DONE)
}

async fn select_speaker(State(app): State<App>, Path(id): Path<u64>) -> ApiResult {
    app.select_speaker(id, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn deselect_speaker(State(app): State<App>, Path(id): Path<u64>) -> ApiResult {
    app.select_speaker(id, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn speaker_volume(State(app): State<App>, Path((id, volume)): Path<(u64, u8)>) -> ApiResult {
    app.speaker_volume(id, volume).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn select_output(State(app): State<App>, Path(id): Path<u32>) -> ApiResult {
    app.select_output(id).await?;
    Ok(DONE)
}

/// Restarts Virgil so MPD gets outputs for sound devices connected since it
/// started: virgild exits and its supervisor (Docker, systemd) brings it back.
async fn restart() -> ApiResult {
    tracing::info!("restart requested from the UI");
    tokio::spawn(async {
        // Let the response go out first.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        std::process::exit(RESTART_EXIT_CODE);
    });
    Ok(StatusCode::ACCEPTED)
}

/// Non-zero, so `Restart=on-failure` (systemd) and Docker's restart policy both bring Virgil back.
const RESTART_EXIT_CODE: i32 = 75;

async fn acquire(State(app): State<App>, Path(name): Path<String>) -> ApiResult {
    app.acquire(&name).await?;
    Ok(DONE)
}

async fn release(State(app): State<App>, Path(name): Path<String>) -> ApiResult {
    app.release(&name).await;
    Ok(DONE)
}

async fn homekit_reset(State(app): State<App>) -> ApiResult {
    let homekit = app.homekit.as_ref().ok_or_else(|| ApiError::not_found("HomeKit is off"))?;
    homekit.reset()?;
    Ok(DONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etags_match_weakly() {
        let sent = |value: &'static str| HeaderValue::from_static(value);
        assert!(etag_matches(&sent("\"7\""), "\"7\""));
        assert!(etag_matches(&sent("W/\"7\""), "\"7\""), "a proxy compressed the list");
        assert!(etag_matches(&sent("\"6\", W/\"7\""), "\"7\""));
        assert!(etag_matches(&sent("*"), "\"7\""));
        assert!(!etag_matches(&sent("\"70\""), "\"7\""));
        assert!(!etag_matches(&sent(""), "\"7\""));
    }
}
