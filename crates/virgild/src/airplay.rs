//! Shairport Sync's receiver interface, independent of the OwnTone sender.
use std::collections::HashMap;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use tokio::time::{sleep, timeout};
use virgil_core::AirplayTrack;
use zbus::{Connection, zvariant::OwnedValue};

use crate::api::{ApiError, ApiResult};
use crate::app::App;

const SERVICE: &str = "org.gnome.ShairportSync";
const OBJECT: &str = "/org/gnome/ShairportSync";
const REMOTE: &str = "org.gnome.ShairportSync.RemoteControl";
const CACHE: &str = "/var/cache/virgil-airplay";
type Properties = HashMap<String, OwnedValue>;

fn string(map: &Properties, key: &str) -> Option<String> {
    let value = <&str>::try_from(map.get(key)?).ok()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

// The receiver publishes a file URI in its own mount namespace. Only take
// the generated image name, never a path or a network URL from the sender.
fn cover(uri: &str) -> Option<String> {
    let name = uri.strip_prefix("file:///")?.rsplit('/').next()?;
    let (hash, ext) = name.strip_prefix("cover-")?.split_once('.')?;
    (hash.len() == 32 && hash.bytes().all(|c| c.is_ascii_hexdigit()) && matches!(ext, "jpg" | "png" | "tif"))
        .then(|| name.to_owned())
}

fn track(mut props: Properties, modern: bool) -> AirplayTrack {
    let mut meta = props.remove("Metadata").and_then(|v| Properties::try_from(v).ok()).unwrap_or_default();
    let artist = meta
        .remove("xesam:artist")
        .and_then(|v| Vec::<String>::try_from(v).ok())
        .map(|names| names.join(", "))
        .filter(|s| !s.is_empty());
    AirplayTrack {
        title: string(&meta, "xesam:title"),
        artist,
        album: string(&meta, "xesam:album"),
        art: string(&meta, "mpris:artUrl").as_deref().and_then(cover),
        playing: match string(&props, "PlayerState").as_deref() {
            Some("Playing") => Some(true),
            Some("Paused" | "Stopped") => Some(false),
            _ => None,
        },
        // Available describes DACP only. 5.9 also forwards commands over AirPlay 2.
        controls: modern || props.get("Available").and_then(|v| bool::try_from(v).ok()).unwrap_or(false),
    }
}

async fn read(bus: &Connection) -> zbus::Result<AirplayTrack> {
    let props =
        bus.call_method(Some(SERVICE), OBJECT, Some("org.freedesktop.DBus.Properties"), "GetAll", &(REMOTE,)).await?;
    let protocol: OwnedValue = bus
        .call_method(Some(SERVICE), OBJECT, Some("org.freedesktop.DBus.Properties"), "Get", &(SERVICE, "Protocol"))
        .await?
        .body()
        .deserialize()?;
    Ok(track(props.body().deserialize()?, <&str>::try_from(&protocol).ok() == Some("AirPlay 2")))
}

pub async fn monitor(app: App) {
    let mut bus = None;
    loop {
        if app.source().active == "airplay" {
            let result = timeout(Duration::from_secs(2), async {
                if bus.is_none() {
                    bus = Some(Connection::system().await?);
                }
                read(bus.as_ref().unwrap()).await
            })
            .await;
            match result {
                Ok(Ok(track)) => app.set_airplay(Some(track)),
                _ => {
                    bus = None;
                    app.set_airplay(None);
                }
            }
        } else {
            bus = None;
        }
        sleep(Duration::from_secs(1)).await;
    }
}

pub async fn control(State(app): State<App>, Path(action): Path<String>) -> ApiResult {
    let method = match action.as_str() {
        "previous" => "Previous",
        "toggle" => "PlayPause",
        "next" => "Next",
        _ => return Err(ApiError::bad_request("Unknown AirPlay command")),
    };
    let source = app.source();
    if source.active != "airplay" || !source.airplay.is_some_and(|t| t.controls) {
        return Err(ApiError::bad_request("AirPlay controls are unavailable"));
    }
    timeout(Duration::from_secs(3), async {
        Connection::system().await?.call_method(Some(SERVICE), OBJECT, Some(REMOTE), method, &()).await
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| ApiError::upstream(anyhow::anyhow!("AirPlay receiver did not respond")))?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn art(State(app): State<App>, Path(name): Path<String>) -> ApiResult<Response> {
    let missing = || ApiError::not_found("AirPlay artwork unavailable");
    if app.source().airplay.and_then(|t| t.art).as_deref() != Some(&name) {
        return Err(missing());
    }
    let path = std::path::Path::new(CACHE).join(&name);
    let meta = tokio::fs::symlink_metadata(&path).await.map_err(|_| missing())?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
        return Err(missing());
    }
    let data = tokio::fs::read(path).await.map_err(|_| missing())?;
    let mime = mime_guess::from_path(name).first_raw().ok_or_else(missing)?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "private, max-age=3600"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        data,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    #[test]
    fn receiver_metadata_without_dacp() {
        let mut meta = Properties::new();
        meta.insert("xesam:title".into(), Value::from("Title").try_into().unwrap());
        meta.insert("xesam:artist".into(), Value::from(vec!["A", "B"]).try_into().unwrap());
        let mut props = Properties::new();
        props.insert("Metadata".into(), Value::from(meta).try_into().unwrap());
        props.insert("PlayerState".into(), Value::from("Paused").try_into().unwrap());
        props.insert("Available".into(), false.into());
        let t = track(props, true);
        assert!(t.controls);
        assert_eq!(t.artist.as_deref(), Some("A, B"));
        assert_eq!(t.title.as_deref(), Some("Title"));
        assert_eq!(t.playing, Some(false));
        assert!(!track(Properties::new(), false).controls);
    }

    #[test]
    fn only_receiver_image_names() {
        let name = "cover-0123456789abcdef0123456789abcdef.jpg";
        assert_eq!(cover(&format!("file:///tmp/cache/{name}")).as_deref(), Some(name));
        assert_eq!(cover(&format!("https://example.com/{name}")), None);
        assert_eq!(cover("file:///etc/passwd"), None);
        assert_eq!(cover(&format!("file:///tmp/{name}.html")), None);
    }
}
