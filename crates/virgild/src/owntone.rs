//! OwnTone owns discovery, pairing and network playback. MPD remains the only queue.
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use virgil_core::{Output, Speaker};

const ENDPOINT: &str = "http://127.0.0.1:3689/api/outputs";

pub fn is_sender(output: &Output) -> bool {
    output.plugin == "fifo" && output.name == "Virgil AirPlay"
}

#[derive(Deserialize)]
struct Outputs {
    outputs: Vec<Device>,
}

#[derive(Deserialize)]
struct Device {
    #[serde(rename = "type")]
    kind: String,
    #[serde(flatten)]
    speaker: Speaker,
}

impl Outputs {
    // A saved OwnTone selection is stale when MPD is playing directly.
    fn group(self, id: u64, enable: bool, active: bool) -> Result<Vec<String>> {
        let local = self
            .outputs
            .iter()
            .find(|d| d.kind == "ALSA" && d.speaker.name == "Virgil local")
            .context("Configure the Virgil local ALSA output in OwnTone")?
            .speaker
            .id
            .clone();
        let speakers = self.speakers();
        let id = id.to_string();
        let target = speakers.iter().find(|s| s.id == id).context("AirPlay speaker unavailable")?;
        ensure!(!enable || !target.needs_auth_key, "Pair this speaker in OwnTone first");
        let mut ids: Vec<_> = speakers
            .into_iter()
            .filter(|s| if s.id == id { enable } else { active && s.selected })
            .map(|s| s.id)
            .collect();
        if !ids.is_empty() {
            ids.push(local);
        }
        Ok(ids)
    }

    fn verified_speakers(self, ids: &[String]) -> Result<Vec<Speaker>> {
        ensure!(
            ids.iter().all(|id| self.outputs.iter().any(|d| d.speaker.id == *id && d.speaker.selected))
                && self.outputs.iter().all(|d| !d.speaker.selected || ids.contains(&d.speaker.id)),
            "OwnTone could not select the requested rooms"
        );
        Ok(self.speakers())
    }

    fn speakers(self) -> Vec<Speaker> {
        self.outputs
            .into_iter()
            .filter(|d| matches!(d.kind.as_str(), "AirPlay 1" | "AirPlay 2" | "AirPlay"))
            .map(|d| d.speaker)
            .collect()
    }
}

pub struct OwnTone(Client);

impl OwnTone {
    pub fn new() -> Result<Self> {
        Ok(Self(
            Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()?,
        ))
    }

    async fn outputs(&self) -> Result<Outputs> {
        let response = self
            .0
            .get(ENDPOINT)
            .timeout(Duration::from_secs(1))
            .send()
            .await?
            .error_for_status()?
            .json::<Outputs>()
            .await?;
        Ok(response)
    }

    pub async fn speakers(&self) -> Result<Vec<Speaker>> {
        Ok(self.outputs().await?.speakers())
    }

    pub async fn group(&self, id: u64, enable: bool, active: bool) -> Result<Vec<String>> {
        self.outputs().await?.group(id, enable, active)
    }

    pub async fn set(&self, ids: &[String]) -> Result<Vec<Speaker>> {
        self.0.put(format!("{ENDPOINT}/set")).json(&json!({"outputs": ids})).send().await?.error_for_status()?;
        self.outputs().await?.verified_speakers(ids)
    }

    pub async fn pair(&self, id: u64, pin: Option<&str>) -> Result<()> {
        let id = id.to_string();
        let speakers = self.speakers().await?;
        let speaker = speakers.iter().find(|s| s.id == id).context("AirPlay speaker unavailable")?;
        ensure!(!speaker.selected, "Deselect the speaker before pairing");
        ensure!(speaker.needs_auth_key, "Speaker does not require pairing");
        // OwnTone probes a locked speaker on enable, which requests a PIN.
        // Authorization is scoped to the device, never the global pairing endpoint.
        let body = match pin {
            Some(code) => json!({"pin": code}),
            None => json!({"selected": true}),
        };
        let url = format!("{ENDPOINT}/{id}");
        let response = self.0.put(&url).timeout(Duration::from_secs(22)).json(&body).send().await?;
        let speakers = self.speakers().await?;
        let after = speakers.iter().find(|s| s.id == id).context("Speaker disconnected")?;
        if after.selected {
            self.0.put(&url).json(&json!({"selected": false})).send().await?.error_for_status()?;
        }
        if pin.is_some() {
            ensure!(
                response.status().is_success() && !after.needs_auth_key,
                "Pairing failed. Check the code or request a new one."
            );
        }
        Ok(())
    }

    pub async fn volume(&self, id: u64, volume: u8) -> Result<()> {
        let id = id.to_string();
        ensure!(self.speakers().await?.iter().any(|s| s.id == id && s.selected), "Speaker unavailable");
        self.0.put(format!("{ENDPOINT}/{id}")).json(&json!({"volume": volume})).send().await?.error_for_status()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms_follow_the_active_route() {
        let devices =
            [("0", "ALSA", "Virgil local"), ("1", "AirPlay 2", "A"), ("2", "AirPlay", "B")].map(|(id, kind, name)| {
                json!({"id":id, "type":kind, "name":name, "selected":id != "2",
                "volume":50, "needs_auth_key":false})
            });
        let outputs = || serde_json::from_value::<Outputs>(json!({"outputs":devices})).unwrap();
        assert_eq!(outputs().group(2, true, false).unwrap(), ["2", "0"]);
        assert_eq!(outputs().group(2, true, true).unwrap(), ["1", "2", "0"]);
        assert_eq!(outputs().group(2, false, true).unwrap(), ["1", "0"]);
        assert!(outputs().group(1, false, true).unwrap().is_empty());
        assert!(outputs().group(0, true, true).is_err());
        let verified = outputs().verified_speakers(&["1".into(), "0".into()]).unwrap();
        assert_eq!(verified.len(), 2);
        assert!(verified[0].selected);
        assert!(!verified[1].selected);
        assert!(outputs().verified_speakers(&["1".into()]).is_err());
        assert!(outputs().verified_speakers(&["1".into(), "0".into(), "2".into()]).is_err());
    }

    #[test]
    fn only_airplay_speakers_and_lossless_ids() {
        let devices = ["ALSA", "AirPlay 1", "Chromecast", "AirPlay 2"].map(|kind| {
            json!({
                "type":kind, "id":"18446744073709551615", "name":kind, "selected":true,
                "volume":38, "needs_auth_key":false
            })
        });
        let outputs: Outputs = serde_json::from_value(json!({"outputs":devices})).unwrap();
        let speakers = outputs.speakers();
        assert_eq!(speakers.len(), 2);
        assert_eq!(speakers[0].name, "AirPlay 1");
        assert_eq!(speakers[1].name, "AirPlay 2");
        assert_eq!(speakers[1].id, u64::MAX.to_string());
    }
}
