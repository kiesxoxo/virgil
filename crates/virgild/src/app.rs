use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use tokio::sync::{Mutex, Notify, OnceCell, broadcast};
use tracing::{info, warn};
use virgil_core::{
    AddMode, Added, Downloads, HomekitStatus, LOCAL_SOURCE, Outputs, PlayState, PlayerState, Queue, QueueItem,
    ServerEvent, SignalPath, SourceState,
};
use virgil_engine_mpd::MpdEngine;
use virgil_homekit::Switch;
use virgil_library::Library;
use virgil_radio::Nts;

use crate::api::ApiError;
use crate::config::Config;
use crate::downloads::Fetcher;
use crate::owntone::{OwnTone, is_sender};
use crate::signal::{Hw, card_label, parse_cards, read_hw};
use virgil_core::{AirplaySender, Speaker};

/// Latest state of everything the UI shows; `hello` sends it whole.
#[derive(Default)]
struct Snapshot {
    player: PlayerState,
    queue: Queue,
    signal: SignalPath,
    source: SourceState,
    outputs: Outputs,
    homekit: Option<HomekitStatus>,
    downloads: Option<Downloads>,
}

/// Serializes hand-overs of the DAC between local playback and external sources.
#[derive(Default)]
struct Arbiter {
    /// Where local playback was when an external source took over.
    resume: Option<(u32, f64)>,
}

#[derive(Clone)]
pub struct App(Arc<Inner>);

pub struct Inner {
    pub config: Config,
    pub mpd: MpdEngine,
    pub library: Library,
    pub radio: Nts,
    /// The HomeKit accessory, when enabled and running.
    pub homekit: Option<Switch>,
    pub events: broadcast::Sender<ServerEvent>,
    /// Downloads through Lidarr, when set up.
    pub fetch: Option<Fetcher>,
    snapshot: RwLock<Snapshot>,
    arbiter: Mutex<Arbiter>,
    /// Serializes edits so a concurrent change cannot shift a queue position mid-operation.
    queue_edit: Mutex<()>,
    owntone: OnceCell<OwnTone>,
    output_edit: Mutex<()>,
    output_changed: Notify,
    hidden: OnceCell<RwLock<BTreeMap<String, String>>>,
    /// Held from asking MPD how things are until that is stored, so of two readings taken at once
    /// the older can't be the one that stays.
    refreshing: Mutex<()>,
}

impl Deref for App {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl App {
    pub fn new(config: Config, library: Library, radio: Nts, homekit: Option<Switch>, fetch: Option<Fetcher>) -> Self {
        let source = SourceState {
            airplay: None,
            active: LOCAL_SOURCE.into(),
            available: config.sources.keys().cloned().collect(),
        };
        let downloads = fetch.as_ref().map(Fetcher::downloads);
        let snapshot = Snapshot { source, downloads, ..Snapshot::default() };
        App(Arc::new(Inner {
            mpd: MpdEngine::new(&config.mpd),
            library,
            radio,
            homekit,
            events: broadcast::channel(256).0,
            fetch,
            snapshot: RwLock::new(snapshot),
            arbiter: Mutex::default(),
            queue_edit: Mutex::default(),
            owntone: OnceCell::new(),
            output_edit: Mutex::default(),
            output_changed: Notify::new(),
            hidden: OnceCell::new(),
            refreshing: Mutex::default(),
            config,
        }))
    }

    /// `hello` with the player read from MPD just now. The stored state only
    /// changes when MPD reports a change (play, pause, seek, next song), so
    /// mid-song its position is stale; a page connecting then must get where
    /// playback really is. If MPD can't be reached, the stored state is sent.
    pub async fn hello_live(&self) -> ServerEvent {
        self.refresh(false).await;
        self.hello()
    }

    pub fn hello(&self) -> ServerEvent {
        let s = self.snapshot.read().expect("snapshot lock");
        ServerEvent::Hello {
            player: s.player.clone(),
            queue: s.queue.clone(),
            signal: s.signal.clone(),
            source: s.source.clone(),
            library: self.library.status(),
            outputs: s.outputs.clone(),
            homekit: s.homekit.clone(),
            downloads: s.downloads.clone(),
        }
    }

    async fn sender(&self) -> anyhow::Result<&OwnTone> {
        self.owntone.get_or_try_init(|| async { OwnTone::new() }).await
    }

    async fn hidden_rooms(&self) -> anyhow::Result<&RwLock<BTreeMap<String, String>>> {
        self.hidden
            .get_or_try_init(|| async {
                let rooms = match tokio::fs::read(self.config.data_dir.join("hidden-rooms.json")).await {
                    Ok(bytes) => serde_json::from_slice(&bytes)?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
                    Err(e) => return Err(e.into()),
                };
                Ok(RwLock::new(rooms))
            })
            .await
    }

    pub async fn hide_room(&self, id: u64, hide: bool) -> Result<(), ApiError> {
        let _guard = self.output_edit.lock().await;
        if !self.mpd.outputs().await?.iter().any(is_sender) {
            return Err(ApiError::bad_request("AirPlay sender is disabled"));
        }
        let cache = self.hidden_rooms().await?;
        let mut hidden = cache.read().expect("hidden rooms").clone();
        let key = id.to_string();
        if hide {
            let speakers = self.sender().await?.speakers().await?;
            let speaker =
                speakers.iter().find(|s| s.id == key).ok_or_else(|| ApiError::bad_request("Speaker unavailable"))?;
            if self.sending() && speaker.selected {
                return Err(ApiError::bad_request("Deselect the room before hiding it"));
            }
            hidden.insert(key, speaker.name.clone());
        } else {
            hidden.remove(&key);
        }
        let path = self.config.data_dir.join("hidden-rooms.json");
        let temp = path.with_extension("tmp");
        tokio::fs::write(&temp, serde_json::to_vec(&hidden).map_err(anyhow::Error::from)?)
            .await
            .map_err(anyhow::Error::from)?;
        tokio::fs::rename(temp, path).await.map_err(anyhow::Error::from)?;
        *cache.write().expect("hidden rooms") = hidden;
        self.refresh_outputs(None).await;
        Ok(())
    }

    pub async fn pair_room(&self, id: u64, pin: Option<&str>) -> Result<(), ApiError> {
        let _guard = self.output_edit.lock().await;
        if !self.mpd.outputs().await?.iter().any(is_sender)
            || self.hidden_rooms().await?.read().expect("hidden rooms").contains_key(&id.to_string())
        {
            return Err(ApiError::bad_request("Speaker unavailable"));
        }
        let result = self.sender().await?.pair(id, pin).await;
        self.refresh_outputs(None).await;
        result.map_err(ApiError::upstream)
    }

    pub fn request_outputs(&self) {
        self.output_changed.notify_one();
    }

    /// Keep discovery off the MPD event and signal monitoring loops. An edit
    /// already refreshes the snapshot, so skip polls while one is in flight.
    pub async fn monitor_outputs(self) {
        loop {
            tokio::select! {
                () = self.output_changed.notified() => {}
                () = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
            if let Ok(_guard) = self.output_edit.try_lock() {
                self.refresh_outputs(None).await;
            }
        }
    }

    /// Re-reads MPD's outputs, names ALSA cards like `aplay -l` does, and
    /// notes cards that have no output yet (plugged in after MPD started).
    async fn refresh_outputs(&self, verified: Option<Vec<Speaker>>) {
        let mut outputs = match self.mpd.outputs().await {
            Ok(outputs) => outputs,
            Err(e) => return warn!("mpd outputs: {e}"),
        };
        let dir = &self.config.asound_dir;
        let cards = tokio::fs::read_to_string(dir.join("cards")).await.map(|t| parse_cards(&t)).unwrap_or_default();
        for output in outputs.iter_mut().filter(|o| o.plugin == "alsa") {
            if dir.join(&output.name).is_dir() {
                output.label = card_label(dir, &output.name, &cards).await;
            }
        }
        // Cards connected since MPD started, where outputs are named after ALSA
        // cards (the container image).
        let new_cards = if outputs.iter().any(|o| o.plugin == "alsa" && cards.iter().any(|(id, _)| *id == o.name)) {
            cards
                .into_iter()
                .filter(|(id, _)| !outputs.iter().any(|o| o.name == *id))
                .map(|(id, description)| if description.is_empty() { id } else { description })
                .collect()
        } else {
            Vec::new()
        };
        // The reserved FIFO is a transport. Only its speakers can be selected.
        let sender = if let Some(index) = outputs.iter().position(is_sender) {
            let active = outputs.remove(index).enabled;
            let hidden = match self.hidden_rooms().await {
                Ok(hidden) => hidden.read().expect("hidden rooms").clone(),
                Err(e) => return warn!("reading hidden rooms: {e}"),
            };
            let mut speakers = match verified {
                Some(list) => Some(list),
                None => match self.sender().await {
                    Ok(client) => client.speakers().await.ok(),
                    Err(_) => None,
                },
            };
            if let Some(list) = &mut speakers {
                list.retain(|speaker| !hidden.contains_key(&speaker.id));
            }
            Some(AirplaySender { active, speakers, hidden })
        } else {
            None
        };
        self.update(|s| &mut s.outputs, Outputs { outputs, new_cards, sender }, ServerEvent::Outputs);
    }

    pub fn sending(&self) -> bool {
        self.snapshot.read().expect("snapshot lock").outputs.sender.as_ref().is_some_and(|s| s.active)
    }

    pub async fn select_speaker(&self, id: u64, enable: bool) -> Result<(), ApiError> {
        let _guard = self.output_edit.lock().await;
        let outputs = self.mpd.outputs().await?;
        let fifo =
            outputs.iter().find(|o| is_sender(o)).ok_or_else(|| ApiError::bad_request("AirPlay sender is disabled"))?;
        if !enable && !fifo.enabled {
            return Ok(());
        }
        let local = outputs
            .iter()
            .find(|o| o.plugin == "alsa" && o.name == self.config.alsa_card)
            .ok_or_else(|| ApiError::bad_request("Local sound card unavailable"))?;
        let sender = self.sender().await?;
        let hidden = self.hidden_rooms().await?.read().expect("hidden rooms").clone();
        if enable && hidden.contains_key(&id.to_string()) {
            return Err(ApiError::bad_request("Restore the hidden room before selecting it"));
        }
        let rooms = sender.group(id, enable, fifo.enabled).await.map_err(ApiError::upstream)?;
        if rooms.is_empty() {
            return self.return_to_local(local.id).await;
        }
        if rooms.iter().any(|room| hidden.contains_key(room)) {
            return Err(ApiError::bad_request("Switch to local playback before selecting rooms"));
        }
        let verified = match sender.set(&rooms).await {
            Ok(speakers) => Some(speakers),
            Err(e) => {
                // Some receivers only advertise PIN protection on the first connection.
                if !fifo.enabled {
                    let _ = sender.set(&[]).await;
                }
                self.refresh_outputs(None).await;
                return Err(ApiError::upstream(e));
            }
        };
        if fifo.enabled {
            self.refresh_outputs(verified).await;
            return Ok(());
        }
        // MPD releases ALSA as it starts feeding the pipe. OwnTone opens it on first audio.
        if let Err(e) = self.switch_output(fifo.id, verified).await {
            let _ = sender.set(&[]).await;
            return Err(e);
        }
        Ok(())
    }

    async fn return_to_local(&self, id: u32) -> Result<(), ApiError> {
        // Release OwnTone's ALSA handle before MPD tries to open the same device.
        // Direct playback must still be recoverable if the sender has gone away.
        let verified =
            self.sender().await?.set(&[]).await.inspect_err(|e| warn!("could not clear OwnTone outputs: {e}")).ok();
        self.wait_until_dac_free(Duration::from_secs(3)).await;
        self.switch_output(id, verified).await
    }

    pub async fn speaker_volume(&self, id: u64, volume: u8) -> Result<(), ApiError> {
        let _guard = self.output_edit.lock().await;
        if volume > 100 || !self.sending() {
            return Err(ApiError::bad_request("Select an AirPlay speaker and a volume from 0 to 100"));
        }
        self.sender().await?.volume(id, volume).await.map_err(ApiError::upstream)?;
        self.refresh_outputs(None).await;
        Ok(())
    }

    pub async fn select_output(&self, id: u32) -> Result<(), ApiError> {
        let _guard = self.output_edit.lock().await;
        let outputs = self.mpd.outputs().await?;
        if !outputs.iter().any(|o| o.id == id && !is_sender(o)) {
            return Err(ApiError::bad_request("Choose a local sound card"));
        }
        if outputs.iter().any(|o| is_sender(o) && o.enabled) {
            return self.return_to_local(id).await;
        }
        self.switch_output(id, None).await
    }

    async fn switch_output(&self, id: u32, verified: Option<Vec<Speaker>>) -> Result<(), ApiError> {
        let was_playing = self.mpd.status().await?.state == PlayState::Play;
        self.mpd.select_output(id).await?;
        // Switching can still leave MPD paused (e.g. the new device was busy a moment); carry on.
        if was_playing && self.mpd.status().await?.state == PlayState::Pause {
            self.mpd.pause(false).await?;
        }
        self.refresh_outputs(verified).await;
        Ok(())
    }

    /// The ALSA card being played to: the enabled output's, if it names a card, else `alsa_card`.
    pub fn active_card(&self) -> String {
        let s = self.snapshot.read().expect("snapshot lock");
        s.outputs
            .outputs
            .iter()
            .find(|o| o.enabled && o.plugin == "alsa" && self.config.asound_dir.join(&o.name).is_dir())
            .map_or_else(|| self.config.alsa_card.clone(), |o| o.name.clone())
    }

    pub fn player(&self) -> PlayerState {
        self.snapshot.read().expect("snapshot lock").player.clone()
    }

    pub fn queue(&self) -> Queue {
        self.snapshot.read().expect("snapshot lock").queue.clone()
    }

    /// One queue item, by its queue id.
    fn queue_item(&self, id: u32) -> Option<QueueItem> {
        self.snapshot.read().expect("snapshot lock").queue.items.iter().find(|item| item.id == id).cloned()
    }

    pub fn source(&self) -> SourceState {
        self.snapshot.read().expect("snapshot lock").source.clone()
    }

    /// Stores `value` and broadcasts it, unless it is unchanged.
    fn update<T: PartialEq + Clone>(
        &self,
        slot: impl FnOnce(&mut Snapshot) -> &mut T,
        value: T,
        event: fn(T) -> ServerEvent,
    ) {
        let mut snapshot = self.snapshot.write().expect("snapshot lock");
        let slot = slot(&mut snapshot);
        if *slot == value {
            return;
        }
        *slot = value.clone();
        // Sent before the lock is let go, so pages hear of changes in the order they were stored.
        // No subscribers is fine.
        let _ = self.events.send(event(value));
    }

    pub fn set_player(&self, player: PlayerState) {
        self.update(|s| &mut s.player, player, ServerEvent::Player);
    }

    pub fn set_queue(&self, queue: Queue) {
        self.update(|s| &mut s.queue, queue, ServerEvent::Queue);
    }

    pub fn set_signal(&self, signal: SignalPath) {
        self.update(|s| &mut s.signal, signal, ServerEvent::Signal);
    }

    pub fn set_downloads(&self, downloads: Downloads) {
        self.update(|s| &mut s.downloads, Some(downloads), |d| ServerEvent::Downloads(d.expect("just set")));
    }

    pub fn set_homekit(&self, status: HomekitStatus) {
        self.update(|s| &mut s.homekit, Some(status), |s| ServerEvent::Homekit(s.expect("just set")));
    }

    fn set_active_source(&self, name: &str) {
        let mut source = self.source();
        source.active = name.to_string();
        source.airplay = None;
        self.update(|s| &mut s.source, source, ServerEvent::Source);
    }

    pub fn set_airplay(&self, track: Option<virgil_core::AirplayTrack>) {
        let mut snapshot = self.snapshot.write().expect("snapshot lock");
        let source = &mut snapshot.source;
        // A D-Bus read may finish after the DAC has already changed hands.
        if source.active == "airplay" && source.airplay != track {
            source.airplay = track;
            let _ = self.events.send(ServerEvent::Source(source.clone()));
        }
    }

    /// Adds album IDs and artwork from the library.
    fn enrich(&self, mut items: Vec<QueueItem>) -> Vec<QueueItem> {
        for item in &mut items {
            if let Some((album_id, art)) = self.library.lookup(&item.uri) {
                item.album_id = Some(album_id);
                item.art = art;
            }
        }
        items
    }

    /// Re-reads MPD's status, and the queue if it may have changed.
    pub async fn refresh(&self, queue: bool) {
        let _refreshing = self.refreshing.lock().await;
        let player = match self.mpd.status().await {
            Ok(player) => player,
            Err(e) => return warn!("mpd status: {e}"),
        };
        let version = player.queue_version;
        self.set_player(player);
        if queue {
            let _edit = self.queue_edit.lock().await;
            match self.mpd.queue().await {
                Ok(items) => {
                    self.set_queue(Queue { version, items: self.enrich(items) });
                }
                Err(e) => warn!("mpd queue: {e}"),
            }
        }
    }

    pub async fn add(
        &self,
        uris: &[String],
        mode: AddMode,
        play: bool,
        start: usize,
        estimate: bool,
    ) -> Result<Added, ApiError> {
        let edit = self.queue_edit.lock().await;
        let (at, position, ahead) = if mode == AddMode::Replace {
            (None, 1, 0.0)
        } else {
            let status = self.mpd.status().await?;
            let next = status.song_pos.map(|pos| pos + 1);
            let remaining = if estimate && next.is_some() { (status.duration - status.elapsed).max(0.0) } else { 0.0 };
            if mode == AddMode::Next && next.is_some() {
                (next, 1, remaining)
            } else {
                // Appending (including Play next with no current song).
                let from = next.unwrap_or(0);
                let count = status.queue_length.saturating_sub(from);
                let mut ahead = remaining;
                if needs_playlist(count, play, estimate) {
                    ahead += self.mpd.queue().await?.iter().skip(from as usize).map(|item| item.duration).sum::<f64>();
                }
                (None, count + 1, ahead)
            }
        };
        let ids = self.mpd.add_ids(uris, at, mode == AddMode::Replace).await?;
        drop(edit);
        if play {
            self.claim_local().await;
            self.mpd.play_id(ids[start]).await?;
            return Ok(Added { ids, position: 0, ahead: 0.0 });
        }
        Ok(Added { ids, position, ahead })
    }

    pub async fn remove(&self, id: u32) -> Result<(), ApiError> {
        let _edit = self.queue_edit.lock().await;
        Ok(self.mpd.delete_id(id).await?)
    }

    pub async fn move_item(&self, id: u32, to: u32) -> Result<(), ApiError> {
        let _edit = self.queue_edit.lock().await;
        Ok(self.mpd.move_id(id, to).await?)
    }

    pub async fn clear(&self) -> Result<(), ApiError> {
        let _edit = self.queue_edit.lock().await;
        Ok(self.mpd.clear_except_current().await?)
    }

    /// Picks up album ids and artwork the library learned since the queue was read. The queue is
    /// held from reading it to storing it again: one read from MPD meanwhile isn't overwritten
    /// with the older one.
    pub fn reenrich_queue(&self) {
        let mut snapshot = self.snapshot.write().expect("snapshot lock");
        let items = self.enrich(snapshot.queue.items.clone());
        if items != snapshot.queue.items {
            snapshot.queue.items = items;
            let _ = self.events.send(ServerEvent::Queue(snapshot.queue.clone()));
        }
    }

    /// Starts or resumes local playback, taking the DAC back if needed.
    pub async fn play(&self) -> Result<(), ApiError> {
        let resume = self.claim_local().await;
        let status = self.mpd.status().await?;
        match status.state {
            PlayState::Pause => self.mpd.pause(false).await?,
            PlayState::Play => {}
            PlayState::Stop => {
                // Pick up where an external source interrupted us, if that song is still queued.
                if let Some((id, at)) = resume {
                    if self.mpd.seek_id(id, at).await.is_ok() {
                        return Ok(());
                    }
                }
                self.mpd.play().await?;
            }
        }
        Ok(())
    }

    /// Pauses local playback. Radio stops instead: resuming then picks it up
    /// live rather than minutes behind, or not at all once the server hangs up.
    pub async fn pause_local(&self) -> Result<(), ApiError> {
        if self.playing_stream() {
            self.mpd.stop().await?;
        } else {
            self.mpd.pause(true).await?;
        }
        Ok(())
    }

    /// Silences whatever plays: ends an external source's session, pauses
    /// local playback. Where an external source interrupted local playback is
    /// kept, so playing again resumes there.
    pub async fn turn_off(&self) -> Result<(), ApiError> {
        {
            let _arbiter = self.arbiter.lock().await;
            self.end_external().await;
        }
        if self.mpd.status().await?.state == PlayState::Play {
            self.pause_local().await?;
        }
        Ok(())
    }

    /// The current queue item is an internet radio stream.
    pub fn playing_stream(&self) -> bool {
        let s = self.snapshot.read().expect("snapshot lock");
        s.queue.items.iter().any(|item| Some(item.id) == s.player.song_id && is_stream(&item.uri))
    }

    /// Plays a radio stream now, right after the current song, so the queue
    /// carries on with the next song after it. A station that was playing
    /// makes way for this one instead of piling up in the queue.
    pub async fn play_stream(&self, uri: &str) -> Result<(), ApiError> {
        self.claim_local().await;
        // Before asking where playback is: a request from another phone mustn't shift it meanwhile.
        let _edit = self.queue_edit.lock().await;
        let status = self.mpd.status().await?;
        let current = status.song_id.and_then(|id| self.queue_item(id));
        if let Some(current) = current.as_ref().filter(|item| item.uri == uri) {
            // Already the current item: (re)start it, live.
            return Ok(self.mpd.play_id(current.id).await?);
        }
        let at = status.song_pos.map(|pos| pos + 1);
        let ids = self.mpd.add_ids(&[uri.to_string()], at, false).await?;
        self.mpd.play_id(ids[0]).await?;
        if let Some(previous) = current.filter(|item| is_stream(&item.uri)) {
            self.mpd.delete_id(previous.id).await?;
        }
        Ok(())
    }

    /// An external source is about to open the DAC (called from its hook, e.g.
    /// shairport-sync's `run_this_before_play_begins`). Stops local playback
    /// and returns once ALSA reports the device closed.
    pub async fn acquire(&self, name: &str) -> Result<(), ApiError> {
        if !self.config.sources.contains_key(name) {
            return Err(ApiError::not_found(format!("unknown source {name:?}")));
        }
        let mut arbiter = self.arbiter.lock().await;
        if self.source().active == LOCAL_SOURCE {
            match self.mpd.status().await {
                Ok(status) if status.state != PlayState::Stop => {
                    arbiter.resume = status.song_id.map(|id| (id, status.elapsed));
                    self.mpd.stop().await?;
                }
                Ok(_) => {}
                // MPD down means it is not holding the device either.
                Err(e) => warn!("mpd unreachable while yielding the DAC: {e}"),
            }
        }
        info!("DAC handed to {name}");
        self.set_active_source(name);
        drop(arbiter);
        self.wait_until_dac_free(Duration::from_secs(2)).await;
        Ok(())
    }

    /// The external source finished (its `run_this_after_play_ends` hook).
    pub async fn release(&self, name: &str) {
        let _arbiter = self.arbiter.lock().await;
        if self.source().active == name {
            info!("DAC released by {name}");
            self.set_active_source(LOCAL_SOURCE);
        }
    }

    /// Takes the DAC back for local playback, running the active external
    /// source's `preempt` command. Returns where local playback was interrupted.
    pub async fn claim_local(&self) -> Option<(u32, f64)> {
        let mut arbiter = self.arbiter.lock().await;
        self.end_external().await;
        arbiter.resume.take()
    }

    /// Makes the active external source let go of the DAC (its `preempt`
    /// command) and waits for the device. Call with the arbiter locked.
    async fn end_external(&self) {
        let active = self.source().active;
        if active != LOCAL_SOURCE {
            info!("taking the DAC back from {active}");
            if let Some(command) = self.config.sources.get(&active).and_then(|s| s.preempt.as_deref()) {
                run_shell(command).await;
            }
            self.set_active_source(LOCAL_SOURCE);
            self.wait_until_dac_free(Duration::from_secs(3)).await;
        }
    }

    async fn wait_until_dac_free(&self, timeout: Duration) {
        let path = self.config.hw_params_path(&self.active_card());
        let deadline = Instant::now() + timeout;
        while matches!(read_hw(&path).await, Hw::Open(_)) {
            if Instant::now() >= deadline {
                warn!("DAC still busy after {timeout:?}");
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

/// An internet stream rather than a file from the library.
pub fn is_stream(uri: &str) -> bool {
    uri.starts_with("http://") || uri.starts_with("https://")
}

async fn run_shell(command: &str) {
    let status = tokio::process::Command::new("sh").arg("-c").arg(command).kill_on_drop(true).status();
    match tokio::time::timeout(Duration::from_secs(5), status).await {
        Ok(Ok(status)) if status.success() => {}
        Ok(Ok(status)) => warn!("`{command}` exited with {status}"),
        Ok(Err(e)) => warn!("`{command}` failed to start: {e}"),
        Err(_) => warn!("`{command}` timed out"),
    }
}

fn needs_playlist(upcoming: u32, play: bool, estimate: bool) -> bool {
    estimate && !play && upcoming > 0
}

#[test]
fn append_only_reads_the_playlist_for_requested_wait_times() {
    assert!(!needs_playlist(1000, false, false));
    assert!(needs_playlist(1000, false, true));
    assert!(!needs_playlist(1000, true, true));
    assert!(!needs_playlist(0, false, true));
}
