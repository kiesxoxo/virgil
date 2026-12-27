# Virgil

A headless, bit-perfect music player for a Raspberry Pi with a HiFiBerry Digi2 Pro:
a fast web UI for your local library, NTS Radio's live channels and Infinite Mixtapes, plus
AirPlay 2 (multi-room, no subscription).

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/phones-dark.png">
    <img src="docs/screenshots/phones-light.png" alt="Virgil’s Deck layout on a phone showing the album grid, album details, Queue and Now Playing">
  </picture>
</p>

```sh
docker pull ghcr.io/kiesxoxo/virgil:latest
```

```
 phone / laptop ──HTTP + WebSocket──▶ virgild (Rust) ──MPD protocol──▶ MPD ──hw:──▶ Digi2 Pro ──S/PDIF──▶ DAC
                                        │    ▲
                    shairport-sync ─────┘    └── /proc/asound/…/hw_params (signal path)
                    (AirPlay 2, hooks)
```

- **MPD** decodes and plays: gapless playback, per-track format switching, DoP, straight to `hw:`.
- **virgild** owns everything else: the library index (SQLite + FTS5), artwork thumbnails, the
  queue UI, live state over WebSocket, what's on NTS, and who gets the DAC (local playback vs AirPlay).
- **Web UI**: SvelteKit 3 (Svelte 5) SPA, embedded in the virgild binary. Browse by album,
  artist or genre and search songs. On phones, Deck puts all six tabs at the bottom and page controls
  just above the player. The app supports light and dark modes and installs on the home screen.
- **The music** is only read. Tags, covers and files are another tool's job (Lidarr, say): covers
  come from a `cover.*` image in the album folder or a picture embedded in the files, as MPD reads them.
  With Lidarr configured, Virgil also checks Lidarr's local cover cache for missing artwork.
  It matches the track path under the artist folder, saves thumbnails only in Virgil's data
  directory and retries missing covers on library sync and every six hours.
  With Lidarr set up, Virgil can still ask for music it doesn't have (see [Downloads](#downloads)).

## Bit-perfect, verified

MPD sends audio to `hw:CARD=sndrpihifiberry` with no mixer, resampler or format conversion
([deploy/mpd.conf](deploy/mpd.conf)). virgild then *checks* it: twice a second it compares MPD's
decoder format with what ALSA reports the card is receiving and shows the verdict in the UI:

| Badge | Meaning |
|---|---|
| **Bit-perfect** | Same rate and channels; bit depth equal or zero-padded (16-bit in a 32-bit frame is still exact). |
| **Bit-perfect · DoP** | DSD64 carried as DoP at 176.4 kHz. |
| **Resampled** | The file exceeds the Digi2 Pro (above 192 kHz), so MPD's soxr downsampled it. |
| **Converted** | Float source, channel change or truncation. |
| **AirPlay** | AirPlay owns the DAC: synchronized across rooms, by design not bit-perfect. |

For local playback, volume is never touched in software. Set it on your DAC or amp.

## NTS Radio

The Radio tab is laid out like Atonemo's NTS Radio Player: NTS 1 and
NTS 2 with the show on air (artwork, host location, times, what's next), and the sixteen Infinite
Mixtapes as a grid of their icons. A station plays right after the current song, so skipping
forward carries on with your queue; picking another station replaces it rather than piling up.
Play/pause stops a stream and starts it again live.

The schedule comes from NTS's public API through virgild, which caches it until the show on air
ends. NTS 1 and NTS 2 play NTS's 256 kbps MP3 streams. The mixtapes play as 256 kbps AAC: NTS
serves those as HLS, which MPD can't play, so virgild fetches the chunks (over HTTPS, certificates
checked) and hands MPD one continuous AAC stream on `127.0.0.1`. Either way the source is lossy; the
signal path still checks the last step to the DAC. Radio needs the Pi to reach the internet.

## AirPlay and the DAC

`hw:` devices are exclusive, so exactly one source may hold the DAC:

1. An iPhone starts AirPlay → shairport-sync runs `virgild ctl acquire airplay` → virgild stops MPD
   (remembering the position), waits until ALSA reports the device closed, and returns.
2. The session ends → `virgild ctl release airplay`.
3. You press play in the web UI during AirPlay → virgild calls shairport-sync's D-Bus
   `DropSession`, waits for the DAC, then plays (resuming where AirPlay interrupted).

Each Pi is an ordinary AirPlay 2 speaker; group rooms from Control Center on the iPhone or Mac.

## Multi-room playback (optional)

In **Settings › Output**, check one or more AirPlay rooms to play alongside the
HiFiBerry. OwnTone synchronizes the local digital output (fixed level) and the
selected speakers from one MPD feed at 16-bit, 44.1 kHz stereo. Each AirPlay
speaker has its own volume. Allow time for buffering when changing rooms.
Uncheck the last room or choose **Local only** to return to direct MPD playback
with the usual bit-perfect checks.

The sender overlay needs access to /dev/snd. For another sound card, match the
card in owntone.conf to ALSA_CARD. Keep the nickname "Virgil local" and use the
bundled sender build for fixed-level output without a hardware mixer.

The sender runs separately from the AirPlay receiver. In the directory containing
`compose.yaml`, place [compose.sender.yaml](docker/compose.sender.yaml),
[Dockerfile.sender](docker/Dockerfile.sender) and [owntone.conf](docker/owntone.conf)
from the same revision. Use a Virgil image built with FIFO support. From a source
checkout, run these commands to build and start both images.

```bash
docker build -t ghcr.io/kiesxoxo/virgil:sender .
cd docker
export VIRGIL_VERSION=sender
docker compose -f compose.yaml -f compose.sender.yaml up -d --build
```

For a published image with sender support, skip the local build and use your usual
image tag. Keep both `-f` arguments for future Compose commands. The first run builds
OwnTone 29.4 with a small patch so that discovery and AirPlay timing can use the LAN
while its web controls stay on loopback. It ignores services advertised by the Pi
itself. The sender needs the host Avahi service, free ports 3689 and 3688, and a
shared named pipe. It can access the sound devices, but the music folder stays private to MPD.

The overlay sets `AIRPLAY_SENDER=on` independently of `AIRPLAY`. If you supply a
custom MPD configuration, include the `Virgil AirPlay` FIFO output shown in
[entrypoint.sh](docker/entrypoint.sh) and create the pipe before MPD starts.
In **Settings › Output**, choose **Pair** and enter the four-digit AirPlay code
displayed on the receiver. Select the room separately to start streaming.
Some receivers only report that they need pairing after the first connection
attempt. Use the crossed-out eye beside an inactive device to hide it on all
Virgil clients. Expand **Hidden devices** to restore it, even while offline.
If the speaker goes offline, select another output in Virgil.

To disable sending, first select a local card, then run
`docker compose -f compose.yaml -f compose.sender.yaml stop owntone` and
`docker compose -f compose.yaml up -d virgil`. The sender's pairing data stays in
the `sender-cache` volume.

## Apple Home and Siri

virgild is also a HomeKit accessory: a switch named *Virgil* that is on while anything plays (the
library, radio or AirPlay). "Hey Siri, turn off Virgil" pauses the library, stops radio and ends an
AirPlay session; "turn on Virgil" resumes where it left off. It works from a HomePod and in scenes
and automations too, through your home hub.

To add it, open *Settings › Apple Home* in the web UI on your iPhone and tap *Add to Home*, or in
the Home app choose *Add Accessory › More options…* and enter the setup code shown there. The
Home app warns that it is uncertified; add it anyway. Rename it or put it in a room in the Home app.

virgild speaks HAP (HomeKit Accessory Protocol) on TCP port 51827 itself, and advertises through
the Pi's avahi-daemon over D-Bus. If the accessory was removed from the Home app while Virgil was
offline, use *Reset* in Settings so it can be added again.

## Downloads

Virgil requests whole albums through [Lidarr](https://lidarr.audio). Lidarr manages the music
files and Virgil rescans the folder after import. Missing tracks are listed for reference.

- **Search** the library (albums or artists) and, below the results, *Find “…” to download* looks
  the words up in Lidarr's catalogue (MusicBrainz, through Lidarr's metadata server): artists and
  albums. An artist Lidarr doesn't follow yet shows their albums once you ask (*Show their albums*
  adds them to Lidarr, wanting nothing).
- **Artist pages** list *Not in library*: the albums Lidarr knows by them that you have none of.
- **Album pages** list the songs that are *Missing*, when Lidarr says the album has more.

For a whole album, Virgil asks Lidarr to monitor it and follows any download already in its queue.
If needed, Lidarr searches its indexers (including Soulseek through slskdpp, when configured) and
chooses a release for its quality profile.

Track progress in *Settings › Downloads*. Virgil saves album requests in the data directory
in `downloads.json` and resumes them after a restart.

If a release finishes downloading but Lidarr rejects it, review the match in *Lidarr › Activity ›
Queue*. After correcting the import, use *Try again* in Virgil. Virgil checks what Lidarr already
has and rescans the music folder. If MPD didn't pick up the files, retrying the rescan skips the
download. For an incomplete album, *Downloads* shows how many tracks Lidarr imported.

Configure slskdpp in Lidarr if you use it. Virgil ignores old slskdpp settings and skips saved
single-song jobs. Transfers already running in slskdpp can be managed there.

Lidarr's root folder must be the folder MPD plays from, under any name. For Docker, set these
variables in `compose.yaml`.

| Variable | |
|---|---|
| `LIDARR_URL` | e.g. `http://nas:8686`; downloads are off without it |
| `LIDARR_API_KEY` | Lidarr › Settings › General › API Key |
| `LIDARR_ROOT` | Lidarr's root folder for this library, if it has more than one |

For native installs, see the Lidarr section of [deploy/virgild.toml](deploy/virgild.toml).

## Layout

```
crates/core        wire types; `cargo test -p virgil-core` regenerates web/src/lib/types/*.ts
crates/engine-mpd  MPD protocol client and typed commands (the playback-engine seam)
crates/library     MPD database → SQLite projection, search, artwork cache
crates/radio       NTS: live channels, Infinite Mixtapes, HLS relay
crates/fetch       Lidarr catalogue and album downloads
crates/homekit     the Apple Home switch (HAP over IP)
crates/virgild     the daemon: HTTP API, WebSocket, DAC arbitration, signal path, embedded UI
web/               SvelteKit 3 app (Tailwind 4, Lucide icons)
deploy/            native install: mpd.conf, shairport-sync.conf, virgild.toml, systemd unit, boot config
docker/            container install: compose.yaml, entrypoint, AirPlay config and D-Bus policy
scripts/           cross-build and deploy helpers
```

## Develop (WSL or Linux)

Needs Rust (stable), Node 22.17+, and for Pi builds [zig](https://ziglang.org) +
[cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild).

```bash
cargo test --workspace                  # also regenerates the TypeScript types
scripts/dev.sh                          # MPD + a generated test library + virgild on :8080
```

`scripts/dev.sh` needs `mpd`, `flac` and `python3` (`sudo apt install mpd flac`). It builds a
small FLAC library in `~/virgil-dev` (silent audio, real tags, 16/44.1 up to 24/192, folder and
embedded artwork, a multi-disc album and an untagged compilation) and plays through MPD's null
output. Without a DAC the signal path reads *Unverified*; everything else behaves as on the Pi.

For UI work, run `npm run dev` in `web/` with virgild running (it proxies `/api` and `/art`).
Point it at the Pi instead with `VIRGIL_URL=http://virgil.local npm run dev`.

Debug builds read `web/build` from disk, so `npm run build` + refresh is enough; release builds
embed it.

## Install on the Pi with Docker (recommended)

[`ghcr.io/kiesxoxo/virgil`](https://github.com/kiesxoxo/virgil/pkgs/container/virgil) (linux/arm64 and
linux/amd64) bundles virgild and MPD. The `latest` tag follows successful builds on `main`. AirPlay 2 runs next
to it in the official [`mikebrady/shairport-sync`](https://hub.docker.com/r/mikebrady/shairport-sync)
image. [docker/compose.yaml](docker/compose.yaml) wires the two together.

On **Raspberry Pi OS Lite (64-bit)**:

1. Append [deploy/config.txt](deploy/config.txt) to `/boot/firmware/config.txt`, reboot, and check
   `cat /proc/asound/cards` lists `sndrpihifiberry`.
2. Install Docker: `curl -fsSL https://get.docker.com | sh`, then `sudo usermod -aG docker $USER`
   and log in again.
3. Let the AirPlay container publish its D-Bus interface on the Pi's bus (Virgil uses it to end an
   AirPlay session when you press play):

   ```bash
   sudo curl -fsSL -o /etc/dbus-1/system.d/shairport-sync-dbus.conf \
     https://raw.githubusercontent.com/kiesxoxo/virgil/main/docker/shairport-sync-dbus.conf
   sudo systemctl reload dbus
   ```

4. Fetch the compose file and AirPlay config, set your music folder in `compose.yaml`
   (`/mnt/music` by default), and start:

   ```bash
   mkdir -p ~/virgil && cd ~/virgil
   curl -fsSLO https://raw.githubusercontent.com/kiesxoxo/virgil/main/docker/compose.yaml
   curl -fsSLO https://raw.githubusercontent.com/kiesxoxo/virgil/main/docker/shairport-sync.conf
   docker compose up -d
   ```

5. Open `http://<hostname>.local/` on your phone and *Add to Home Screen*.

To pin a [release](https://github.com/kiesxoxo/virgil/releases), set `VIRGIL_VERSION=0.16.3`
in the Compose project's `.env` file (use the desired version without `v`). The bundled Compose
file uses this value for both the image tag and the running daemon. Older Compose files need
both settings from [docker/compose.yaml](docker/compose.yaml). Without a version, CI images
report their original build number as `0.0.N`. Docker does not pass image tags to the process.

Update with `docker compose pull && docker compose up -d`. If the Pi has no internet access, push
the image from your computer instead (`scripts/push-image.sh user@pi`), then run
`docker compose up -d --pull never` on the Pi.

### AirPlay 2 artwork and controls

While receiving AirPlay, Virgil’s player bar and Now Playing show the track and
cover supplied by the sender. Previous, play/pause and next (P, Space and N)
control the sender. Tap the track to open Now Playing and choose **Play from
library here** to take the DAC back. Some apps omit metadata or ignore commands.

For existing Docker installations, update Virgil and merge the Shairport Sync 5.9
image and both `airplay-art` mounts and volume declaration from
[docker/compose.yaml](docker/compose.yaml). Run `docker compose up -d` while
AirPlay is idle. Only Shairport writes to this dedicated cache. For native
installations, update virgild and rerun `deploy/install-airplay2.sh` (preserve
any local receiver settings before replacing its config).
Check that `docker compose exec shairport-sync shairport-sync -V` (native: `shairport-sync -V`)
includes `AirPlay2` and `mrp`.

Start AirPlay from one Apple device. On another device on the same network, open
Control Centre → AirPlay → **All Speakers and TVs** and select the speaker to see
artwork and control playback. In Apple Home, tap the AirPlay speaker, separate from
Virgil’s Siri switch. These controls apply to the AirPlay stream, not local MPD playback.

If the speaker was already paired, [Shairport Sync recommends](https://github.com/mikebrady/shairport-sync/releases/tag/5.9)
removing and re-adding it in Home and updating any affected automations. If access
still fails, check **Home Settings → Speakers & TV**. **Anyone on the Same Network**
allows other users on that network to access the speaker.

### Music storage and configuration

Music on a NAS: mount the share on the Pi at `/mnt/music`, e.g. with this `/etc/fstab` line and a
`credentials` file holding `username=` and `password=` (mode 600):

```
//nas/share/Music  /mnt/music  cifs  credentials=/etc/samba/credentials-nas,ro,iocharset=utf8,nofail,_netdev  0  0
```

The bind in `compose.yaml` uses `propagation: rslave`, so the share shows up even when it is
mounted after the container started. Network shares send no change notifications: use *Rescan*
in Settings after adding music.

Settings live in `compose.yaml`:

| Variable | Default | |
|---|---|---|
| `VIRGIL_PORT` | `80` | Web UI port (also change it in `shairport-sync.conf`'s hooks) |
| `ALSA_CARD` | `sndrpihifiberry` | DAC card id from `cat /proc/asound/cards` |
| `MPD_DOP` | `yes` | DSD64 as DoP; `no` if your DAC does not accept DoP |
| `AIRPLAY` | `on` | `off` if you run Virgil without the shairport-sync container |
| `HOMEKIT` | `on` | `off` to disable Virgil’s Siri switch |

To take full control, mount your own `/config/mpd.conf` and/or `/config/virgild.toml` into the
`virgil` container. Both containers use host networking (AirPlay 2, mDNS and NQPTP need it) and the
Pi's own avahi-daemon. Don't also run MPD or shairport-sync natively: only one program can hold
the DAC.

Use wired Ethernet: Wi-Fi power saving causes AirPlay dropouts.

## Install on the Pi natively

On **Raspberry Pi OS Lite (64-bit)**:

1. Append [deploy/config.txt](deploy/config.txt) to `/boot/firmware/config.txt`, reboot, and check
   `cat /proc/asound/cards` lists `sndrpihifiberry`.
2. `sudo apt install mpd` and mount your music at `/mnt/music` (or change `music_directory`).
3. AirPlay 2: copy `deploy/` to the Pi and run `deploy/install-airplay2.sh` (builds NQPTP and
   shairport-sync with AirPlay 2 and D-Bus support, installs the config, enables both).
4. From your dev machine:

   ```bash
   scripts/build-pi.sh
   scripts/deploy.sh pi@virgil.local --configs
   ```

5. Open `http://<hostname>.local/` on your phone and *Add to Home Screen*.

## API

All commands are plain HTTP; state changes arrive on `GET /api/ws` (`hello` first, then deltas).

```
POST   /api/player/{play,pause,toggle,stop,next,previous}
POST   /api/airplay/{previous,toggle,next}
GET    /api/airplay/art/{name}     current source.airplay.art only
POST   /api/player/seek            {"seconds": 42}
POST   /api/player/modes           {"repeat": true, "random": false, "single": false, "consume": false}
GET    /api/queue
POST   /api/queue                  {"album": "<id>", "uris": [], "mode": "append|next|replace", "play": true, "start": "<uri>"}
POST   /api/queue                  {"albums": ["<id>", "<id>"], "mode": "replace", "play": true, "estimate": false}
DELETE /api/queue                  (clear)
DELETE /api/queue/{id}
POST   /api/queue/{id}/play
POST   /api/queue/{id}/move        {"to": 3}
GET    /api/library                 counts, scan status, revision
GET    /api/library/albums          all albums (ETag = revision)
GET    /api/library/albums/{id}
GET    /api/library/search?q=…
POST   /api/library/rescan
GET    /api/library/albums/{id}/missing   the album as Lidarr has it: every track, `have` or not
GET    /api/catalog/search?q=…            artists and albums in Lidarr's catalogue
GET    /api/catalog/artists/{mbid}        every album Lidarr has of an artist
POST   /api/catalog/artists/{mbid}        the same, having Lidarr follow them (wanting nothing) to list them
GET    /api/catalog/artist?name=…         Lidarr's albums by an artist that the library has none of
GET    /api/catalog/albums/{mbid}         one album (MusicBrainz release group), tracks once Lidarr has it
GET    /api/downloads
POST   /api/downloads                     {"album": "<mbid>"}   202
POST   /api/downloads/{id}/retry
DELETE /api/downloads/{id}                (remove from the list, Lidarr carries on)
POST   /api/sources/{name}/{acquire,release}
GET    /art/{key}-{300,600,1000}.jpg     immutable
```

For repeated songs, `POST /api/queue` accepts `startIndex`, the zero-based position within the added songs.
It takes precedence over `start`.

`POST /api/queue` returns the new queue IDs, position and estimated wait in seconds
(`{"ids", "position", "ahead"}`). The API has no authentication; keep the Pi on a trusted network.

## Releasing

After CI passes on the current `main` commit, run `scripts/release.sh vX.Y.Z` with Git and
the authenticated GitHub CLI. This pushes only a tag. Do not bump Cargo or npm versions
or make a release commit. The release workflow checks that exact commit, copies its
multi-architecture manifest to the version tag, verifies the digest and creates the GitHub release.

Main pushes with unchanged Docker inputs reuse the previously smoke-tested manifest.
Run CI manually on `main` to refresh external base images or OS packages. When adding a
Dockerfile input, include it in the `git ls-tree` list in the CI workflow.
