# Stellarr Media

Stellarr Media (`stellarr-media` in `media/`) is Stellarr's Rust WebRTC Selective Forwarding Unit (SFU) built on `str0m`. Every voice channel and 1:1 call connects to it via a single `max-bundle` `RTCPeerConnection` per participant—rewriting RTP headers per leg without decoding, mixing, or transcoding. See [Voice and RTC protocol](./rtc-protocol.md) for `VoiceState`, audio DSP, and media profiles.

## Architecture summary

| Property | Behavior |
| --- | --- |
| **WebRTC engine & transport** | `str0m` sans-IO ICE-lite + DTLS-SRTP + GoogCC BWE on shared `0.0.0.0:49000` UDP + RFC 4571 passive TCP |
| **Signaling & authorization** | Browser ↔ Hub (`/hubs/app`, `stellarr.v1`) ↔ Loopback Control API (`127.0.0.1:5200`); seats authorized by API |
| **Negotiation & glare** | Browser offers published tracks (`sendonly`, impolite); SFU offers forwarded tracks (`sendonly`, polite) |
| **Track attribution** | Full session track directory mapping SDP `mid` → `{ userId, kind, streamId, heldBack }` |
| **Downlink adaptation** | Per-receiver GoogCC BWE: forwards all subscribed audio first, then video in subscription priority order, pausing excess video (`heldBack: true`) |
| **1:1 E2EE calls** | Browser WebRTC Encoded Transform (`SFrame` AES-256-GCM); SFU forwards opaque ciphertext ([details](#end-to-end-encrypted-calls)) |

```mermaid
flowchart LR
    BrowserA["Participant A"]
    BrowserB["Participant B"]
    Turn["Optional coturn (:3478 / 49160-49200/udp)"]
    Hub["Hub (/hubs/app)"]
    Media["stellarr-media (:49000 UDP + TCP)"]

    BrowserA <-->|"OpenMediaSession / SendMediaSignal"| Hub
    BrowserB <-->|"OpenMediaSession / SendMediaSignal"| Hub
    Hub <-->|"HTTP Control API (127.0.0.1:5200)"| Media

    BrowserA <-->|"Direct UDP"| Media
    BrowserB <-->|"Direct UDP or ICE-TCP"| Media
    BrowserB -.->|"TURN fallback"| Turn <-->|"Local UDP"| Media
```

For remote callers, advertise a reachable IPv4 candidate and forward both UDP and TCP on `STELLARR_MEDIA_PORT` ([Behind NAT](install/requirements.md#behind-nat)).

---

## Hub leg

Implemented in `api/crates/server/src/voice/media.rs`:

- **`OpenMediaSession(channelId) → { sessionId, cameraSimulcast? }`:** Requires an active voice seat ([Voice seats](./rtc-protocol.md#voice-seats-viewchannel-and-connect)). Replaces the previous voice session on the same `userId` without race clobbering. Throws `"Invalid channelId."`, `"Not seated in this voice room."`, or `"Media server is unavailable."`.
- `ActivityCamera(place, { install, access, action })` opens or closes a separate session for the signed-in activity participant. The server selects the media room and revokes access when the launch or hub connection ends.
- **`SendMediaSignal` / `MediaSignal` (`protocolVersion: 1`, `≤ 128 KiB`):**

| `kind` | Direction | Payload |
| --- | --- | --- |
| `offer` | Browser → SFU | `{ "type": "offer", "sdp": "…" }` |
| `answer` | SFU → Browser | `{ "type": "answer", "sdp": "…" }` |
| `offer` | SFU → Browser | `{ "type": "offer", "sdp": "…", "negotiationId": 7, "tracks": [Track] }` |
| `answer` | Browser → SFU | `{ "type": "answer", "sdp": "…", "negotiationId": 7 }` (`409 stale-negotiation` ignored cleanly) |
| `candidate` | Browser → SFU | `RTCIceCandidateInit` or `null`. Accepted from older clients; current clients send none. The SFU is an ICE-lite agent that embeds its own host candidates in SDP, never sends a check, and learns the browser's address from the browser's checks, so a trickled candidate would only queue ahead of the next description. |
| `subscriptions` | Browser → SFU | `{ "mids": ["mic", "focus", "tile"], "thumbnailMids": ["tile"] }`. `mids` gives receiver priority. Optional `thumbnailMids` is a unique subset. |
| `tracks` | SFU → Browser | `{ "tracks": [{ "mid", "userId", "kind", "streamId", "heldBack" }] }` (always complete list, never a diff) |

### Receive subscriptions

- **Opt-in forwarding:** Sessions receive zero RTP packets until sending `subscriptions` (`mids: []` pauses all forwarding; up to `4,096` printable ASCII identifiers in a subscription message). Pre-subscribing unknown `mid`s before answering an SFU offer is supported.
- **Zero renegotiation:** Changing `subscriptions` toggles RTP forwarding immediately (continuing sequence numbers contiguously and sending a rate-limited PLI keyframe on video resume) without altering SDP transceivers.
- **Client ordering:** All microphones → watched screen video + screen audio → focused cameras → remaining visible camera tiles (`VoiceClient.setReceivePreferences`), queued ahead of SDP answers and throttled to `250 ms`.

### Negotiation and track attribution

```mermaid
sequenceDiagram
    participant B as Browser (impolite)
    participant H as Hub (/hubs/app)
    participant M as stellarr-media (polite, :5200)

    B->>H: JoinVoice(channelId) + OpenMediaSession(channelId)
    H->>M: POST /v1/sessions { roomId, userId }
    M-->>B: { sessionId }
    B->>H: SendMediaSignal(offer)
    H->>M: POST /v1/sessions/{id}/offer
    M-->>B: MediaSignal(answer)
    M-->>B: MediaSignal(offer + tracks, negotiationId)
    B->>M: SendMediaSignal(subscriptions) + SendMediaSignal(answer, negotiationId)
```

> [!IMPORTANT]
> Publish tracks strictly via `addTransceiver(track, { direction: "sendonly", streams: [stream] })`—never `addTrack`, which browsers can attach to server-created `recvonly`/`inactive` m-lines.

- **Glare & timeouts:** If a browser offer collides with a pending SFU offer, the browser ignores the SFU offer while `stellarr-media` rolls back, answers the browser, and re-offers with `negotiationId + 1`. A collision is the only rollback. The hub delivers signals in order and loses none, so a browser that is slow to answer, on a link that holds its signals back or with its page busy, still applies the offer. Taking the offer back on a timer and offering new sections would leave the two sides describing different sections. An offer stays pending until its answer; one unanswered for `30 s` closes the session with `error`, and the client replaces it.
- **Stream attribution:** Mic and camera share one `msid` (`cameraStreamId`) for lip-sync; screen video and audio share a separate `msid` (`screenStreamId`, with video listed before audio in `tracks` so receivers classify screen audio before `VoiceSignal` arrives). Unattributed tracks stay muted until present in both `tracks` and `VoiceParticipantChanged`.
- **m-line reuse:** A withdrawn forwarded m-line goes `inactive`, and once the browser has confirmed that, the next track of the same kind for that receiver takes it (new SSRCs, `msid` rewritten to the new publisher's stream) instead of a new m-line, so a description grows with the tracks received at once. A reused `mid` starts unsubscribed, so clients send their whole `subscriptions` list again with every SFU offer, and treat a `mid` whose `userId` or `streamId` changes as one track leaving and another arriving.

### Session closure and seat lifecycle

`MediaSessionClosed` (`reason: "media-restarted" | "transport-timeout" | "error"`) fires only when the SFU drops a session while the user's seat remains active. Leaving voice, disconnecting, switching tabs/rooms, declining a 1:1 call, kicks/bans, or `voice::enforce` permission revocations detach the seat immediately and enqueue `DELETE /v1/sessions/{id}` (`voice/closer.rs`, `2 s` retry, `4,096` queue cap).

---

## Client recovery and proving media quickly

### Proving media quickly

- **Rapid startup sampling:** Samples `getStats()` at `250 ms`, `500 ms`, `1 s`, and `2 s` upon connecting or peer join until RTP advances, then settles to `3 s` intervals (`500 ms` min per-transceiver re-evaluation so `400 ms` DTX silence packets never look stalled).
- **Grace & auto-replacement:** Remote mics have a `3 s` arrival grace window before `transport.media` enters `degraded`. On disconnect (`> 10 s`), SDP/signal error, or `MediaSessionClosed`, the client replaces the SFU session automatically up to `3` times (`2 s`, `4 s`, `8 s` backoff, each stretched by up to half at random so a room does not return in one instant) while keeping local capture tracks alive.

---

## Control API (`127.0.0.1:5200`)

Authenticated with `Authorization: Bearer <media-control-secret>` on all routes except `/v1/health`:

| Endpoint | Response / behavior |
| --- | --- |
| `GET /v1/health` | `200 { status: "ok", version, epoch, rooms, sessions }` |
| `POST /v1/reset` | `200 { epoch, seq: 0 }` |
| `POST /v1/sessions` | `201 { sessionId, epoch, cameraSimulcast: true }` (`422 invalid-request`) |
| `DELETE /v1/sessions/{id}` | `204` (idempotent) |
| `POST /v1/activity-sessions` | Opens a camera session in a dedicated activity room. Reopening replaces the same account’s session in that activity. The account’s voice session continues independently. |
| `POST /v1/sessions/{id}/{offer,answer,candidate,subscriptions}` | `204` (`404 unknown-session`, `409 stale-negotiation`, `422 invalid-*` / `limit-exceeded`, `413 payload-too-large`) |
| `POST /v1/sources` | `{ roomId, userId, streamId }` → `201 { sourceId, epoch }`: sound that is played into a room without a session ([below](#played-sound)). It ends when its `audio` connection was not opened within `10 s` |
| `PATCH /v1/sources/{id}` | `{ roomId?, muted? }` → `204` (`404 unknown-source`): moves it to another room, mutes it |
| `DELETE /v1/sources/{id}` | `204` (idempotent) |
| `GET /v1/sources/{id}/audio` | `101` with `Upgrade: stellarr-source`: the one connection its packets come over. The source ends with it |
| `GET /v1/events?epoch=…&after=…&waitMs=…` | Long-polls up to `256` `signal`/`closed` events (`4,096`-event ring buffer; returns `reset: true` on epoch change or overflow) |
| `GET /v1/stats` | `candidates`, what a session created now advertises, each room's `sources` (`bufferedMs`, `played`, `muted`, `paused`, `bitrateBps`, `redundancyBps`), then per-room/session `ingress`, `egress`, `dropped` (`datagrams`, `packets` turned away by the sending limits), GoogCC `downlink` (`estimateBps`, `forwardedBps`, `desiredBps`, `paddingBps`, `heldBack`, `holds`, `resumes`), `redundancy` (whether the voices it receives come with their RED frames), and `tracks`: each published track's `bitrateBps`, the `redundancyBps` its repeated RED frames add, and the `lossFraction` and `jitterMs` of its way in from the publisher (`null` before the first receiver report), which tells a sender's broken link from a receiver's; of a voice also `lossRuns`, the runs of its frames that never arrived since it began, of one, two, three and four or more (single losses are what Opus's correction and RED repair, longer runs are heard; lost padding and silence skipped by DTX count as none), and `latePackets` |

---

## Media plane and downlink adaptation

### Downlink adaptation

Each receiver runs independent GoogCC bandwidth estimation (`str0m`) from its TWCC feedback (`min(rawEstimate, smoothed3sEstimate)` sampled every `200 ms`, starting at `1 Mbit/s` unpaced until settled for `1 s`):

| Mechanism | Thresholds & behavior |
| --- | --- |
| **Priority & head-of-line rule** | All subscribed audio always forwards unpaced. Video tracks allocate in `subscriptions` order. A held-back video track **within reach** (`cost ≤ 1.5× estimate`) also blocks lower-priority video behind it so small cameras cannot starve a recovering screen share; **out-of-reach** tracks (`> 1.5×`) let smaller tracks pass. |
| **Hold hysteresis** | Triggers when required bitrate exceeds `1.1×` smoothed estimate for `2 s`, or after `300 ms` if raw estimate drops below `2/3` of required bitrate. |
| **Resume backoff** | Resumes once required bitrate stays `≤ 85%` of estimate for `4 s` (doubling up to `64 s` on re-holds within `30 s`; `1 s` after padding proof for newly subscribed tracks). |
| **Padding trials & stagnant reset** | Held tracks within `1.5×` run `6 s` padding probes (`15 s`, `30 s`, `60 s` rests). Stagnant estimates reset after `5 s` (repeating `10 s` → `2 min`). When audio alone exceeds estimate, all video and video padding stop. |

### Picture layers

When the session advertises `cameraSimulcast: true`, the web client publishes two encodings on one MID in an unencrypted call, for a camera and for a screen share. The `main` RID uses the selected camera or share profile. A camera's `thumb` RID targets a 180-pixel short edge, up to 15 fps and 200 kbit/s. A share's `thumb` RID is its low layer: at most 720 lines, 10 fps and 500 kbit/s, so a member whose link cannot carry the preset still sees the share instead of nothing. The publisher's track limits cover the two encodings together.

Each receiver can request thumbnails for selected MIDs. For a larger tile the SFU accounts for earlier subscriptions and can select the smaller encoding when the main one exceeds the remaining downlink budget. It switches on a keyframe and keeps the same receiving MID. An older deployment, an encrypted call, or a browser that negotiates one encoding uses single-stream forwarding. The SFU can still pause a picture and continue forwarding subscribed audio.

### Redundant voice

A voice can travel with redundancy (RED, RFC 2198): every packet carries the previous Opus frame again before its own, so a receiver fills a packet lost on the way from the next one, without asking for it again and without the gap that Opus concealment patches over. It covers isolated losses on the publisher's link and on the receiver's alike; a run of two or more lost packets still has to be concealed.

| Who | What it does |
| --- | --- |
| **Media server** | Enables RED beside Opus, and sends each description back in the browser's own codec order, so the browser decides per section. RED stays session-wide once negotiated (str0m keeps it only when the browser's first description offers it too). The SFU never decodes a frame: for a receiver that negotiated RED it forwards the payload as it came, relabelling every block's payload type when the receiver numbers Opus differently; for a receiver without RED it forwards the newest frame as plain Opus. A RED payload whose headers do not add up, or that carries another codec, is dropped, with a `warn` at most every `10 s`. |
| **Browser** | Chromium offers RED behind Opus, so it sends plain Opus and receives RED. A page that lists RED first for its microphone's section (`setCodecPreferences`) sends that voice in RED; the web client does not yet, and the [browser test](../media/smoke/README.md) does in Chromium. |
| **Downlink** | A voice's repeated frames are measured apart from its newest (`tracks[].redundancyBps` beside `bitrateBps`). A receiver is given them only from room its pictures leave: they stay while the whole fits within `1.1×` the estimate and come back at `85%`, like a picture, and the estimator probes for them while they wait. Without room, the receiver gets the newest frames alone (`downlink.redundancy: false`). The estimate also falls on a link that loses a tenth of its packets at random, so a receiver on such a link may lose the repetition just when it would help. |
| **Encrypted calls** | Never negotiate RED: the media server would have to read and rewrite RED headers inside a sealed payload. An encrypted call's codec list offers Opus alone. |

libwebrtc adds the previous frame only while the packet stays within `1,200` bytes, so a voice at up to about `128 kbit/s` (Auto, Premium and below) carries one, and the Studio profile's `256 kbit/s` frames carry none: RED costs Studio only its one-byte header. Chromium's `getStats` names Opus as the codec of a RED stream in both directions, and counts a packet that RED filled in as received, so a receiver's `packetsLost` understates what the link lost; the media server's stats (`tracks[].redundancyBps`, `lossFraction`, `lossRuns`) and the payload type on the wire (`63` in Chromium) are what show it.

What it is worth, from the browser test (`red` in [media/smoke](../media/smoke/README.md)), with packets lost on the way up:

| Loss | RED | Plain Opus |
| --- | ---: | ---: |
| Every fifth packet, as it starts | `0%` concealed | `17.5%` concealed |
| `12%` at random, one at a time, after the encoder has been told | `0.5%` | `0.5%` |
| `12%` at random in runs of `2.5` on average | `4.5%` | `5.8%` |

Opus's own in-band correction repairs single losses about as well once the receiver's reports have reached the encoder, which takes seconds; RED repairs them from the first packet and at full quality. Neither repairs a run of lost packets, which `lossRuns` shows.

### Played sound

A [bot](./admin/bots.md) that plays in a voice channel has no WebRTC connection. Its Opus packets come over the control API, and the media server publishes them as one more sound of the room: `tracks` names it with the bot's `userId`, it is forwarded through the path of a microphone without being decoded, on an ordinary section, and an existing client plays it without an update. It is an object of its own beside the sessions, and the forwarding looks for receivers among the sessions only, so **nothing of the room can be sent to it**.

- **The connection.** After `101` the caller writes packets, each after its length in two bytes, big-endian (`1` to `1,275`), and four commands in place of a length: `ff01` end, `ff02` flush, `ff03` pause, `ff04` resume. The media server writes 16 bytes at a time: how many packets and ends are gone, and how many of these were ends, as two 64-bit numbers. It does so once a second, when less than `2 s` are left, when an end is reached and after a flush.
- **The clock** is the one of the event loop that sends every other packet. A source holds up to `500` packets (`10 s`) and lets one go every `20 ms`, at a multiple of `20 ms` after its first. Sound that starts from nothing waits for `10` packets or `200 ms`. When the process was held up for more than `200 ms`, the sound goes on later instead of in a burst.
- **Silence.** Five packets of silence follow the last of a sound, and one follows every `400 ms` while there is nothing to play, while it is paused and while it is muted. A client takes a participant who is not muted and of whom nothing arrives for `3 s` for one whose sound was lost.
- **Muted**, a source plays on, and the receivers get the silence.
- **RED.** To a receiver that negotiated it, each packet repeats the one before, as a browser's do, when both fit into `1,200` bytes. The [rules for giving a receiver the repetition](#downlink-adaptation) are those of a voice.
- **Cost**, measured on 2026-12-25 in the release build over real UDP sockets, as a share of one core: `0.3%` with one receiver and `2.0%` with 20, at 128 kbit/s and at 256 kbit/s, next to `2.1%` for a member who speaks to 20. The packets left `20 ms` apart, with a 99th percentile of `20.8 ms` for one receiver and `21.2 ms` for 20, and none was lost.

The API reads what a bot sends over `/hubs/bots/voice`, checks every packet and passes it on (`voice/players/`). It holds no sound of its own beyond one message: what the media server has no room for is not read from the bot.

### Resource limits and current boundaries

The 4,096-entry subscription limit bounds a signaling message. Each receiver has a separate 48-section limit. The SFU forwards packets from memory. SQLite records application data and access changes in the API process. Adding camera viewers multiplies the SFU's outbound traffic with each copy it forwards.

The [15-camera browser test](../media/smoke/README.md#shared-upload-with-15-cameras) compares gallery layouts on a shared 50 Mb/s uplink.

| Limit | Value | On exceed |
| --- | ---: | --- |
| SDP size / Control API body | `128 KiB` / `256 KiB` | `422 invalid-sdp` (or close `error`) / `413 payload-too-large` |
| Published tracks / ICE candidates / remote sockets | `8` / `64` / `64` per session | `422 limit-exceeded` / ignored / dropped |
| Receiving m-lines per session (carrying or offered a track, ending, or idle of either kind) | `48` | Joining: `422 limit-exceeded`; an existing receiver waits for a section of the right kind to become available. Other receivers continue independently |
| Connect / disconnect / unanswered-offer timeouts | `30 s` / `30 s` / `30 s` | Closed with `transport-timeout` / `error` |
| Packets / payload of one published sound | `150/s` / `512 kbit/s`, `1 s` burst (a RED packet stays within `1,200` bytes, `480 kbit/s` at 50 a second). Padding the browser probes its uplink with, numbered with its voice, is forwarded to nobody and not counted: each receiver's numbering runs on past it, as across a pause. A voice packet that arrives behind padding numbered after it is then dropped, and a lost voice packet right before padding leaves no gap for the receiver, so a browser's `packetsLost` can read low; the media server's `lossFraction` and `lossRuns` count every gap | Forwarded to nobody, left out of the track's cost; `dropped.packets` |
| Packets / payload of one published picture | `2,000/s` / `24 Mbit/s`, `1 s` burst | As for a sound |
| TCP media connections | `16` unauthenticated per address (each at most `2 s`), `16` per session once authenticated; `256` unauthenticated and `512` in all | Refused or closed. The address bound counts only connections that have not proven a session, so people behind one NAT do not share the session bound, and filling the unauthenticated pool still takes 16 addresses |
| Datagrams / STUN messages per session | `5,000/s` / `200/s`, `1 s` burst | Dropped before the connection sees them; `dropped.datagrams`; `warn` at most every `10 s`, never closed |

A panic while reading a datagram, candidate or description costs only that input (dropped, or refused like a malformed one), or the one session whose connection already took it (closed with `error`), never the process. Panics are logged through `tracing`: one that ends the process always in full, caught ones in full five times a minute and only counted past that.

A sound's m-line costs about `0.9 KiB` of SDP and a picture's about `3.6 KiB`, so `128 KiB` is reached before `48` m-lines only when more than about 30 of them are pictures; with a microphone and a camera each, 24 other people fill a session.

**Not implemented:** temporal or SVC layer selection, active-speaker switching, session survival across hub reconnects, and IPv6 media sockets.

> [!WARNING]
> Standard server voice channels and unencrypted 1:1 calls use hop-by-hop DTLS-SRTP—media headers and payloads traverse `stellarr-media` memory on your host. Only 1:1 calls in E2EE conversations encrypt media frames end-to-end between browsers.

---

## End-to-end encrypted calls

1:1 calls in E2EE conversations seal every encoded frame inside `web/src/stellarr/lib/voice/e2ee/frameWorker.ts` (`sframe.ts`, `callCrypto.ts`):

```text
| Clear codec prefix (0 / 3 / 10 B) | RFC 9605 SFrame header (keyId + counter) | AES-256-GCM ciphertext | 16 B GCM tag | 1 B prefix len |
```

- **Fail-closed startup & no downgrade:** Refuses to join if WebRTC Encoded Transform, WebCrypto `X25519`, HTTPS, or an active device slot is unavailable; once started encrypted, stays encrypted until hangup.
- **Codec allowlist & clear prefixes:** Negotiates **Opus, VP9** (`0` clear bytes), and **VP8** (`3 B` delta / `10 B` keyframe clear tag) only—blocking H.264 and AV1 whose RTP packetizers parse internal NAL/OBU bytes, and the voice's RED, whose headers the SFU reads.
- **Key derivation & anti-replay:** Derives per-sender `256-bit` AES-GCM keys and `12-byte` salts from the epoch key via `HKDF-SHA256` (`stellarr/e2ee/call/v1|<convId>|<senderId>|<keyIdHex>`), binds `senderId` to the authenticated track directory, enforces a `128`-frame replay window, and delays sender epoch switches by `1.5 s` on mid-call rotation for zero frame loss.
- **Observable metadata:** The host still sees participant IDs, call timing, `VoiceSignal` flags, IP addresses, RTP/RTCP headers, variable video frame sizes, and the SFrame/VP8 clear headers (Opus uses `cbr=1`, `usedtx=0`, and no `ssrc-audio-level` to mask speech cadence).

## Process configuration

| `stellarr-media` variable / API setting | Default | Purpose |
| --- | --- | --- |
| `STELLARR_MEDIA_BIND` | `0.0.0.0:49000` | Shared UDP + passive TCP bind address |
| `STELLARR_MEDIA_PUBLIC_IP` / `STELLARR_MEDIA_PUBLIC_PORT` | empty / bind port | Advertised public IPv4 candidate |
| `STELLARR_MEDIA_PUBLIC_HOST` | empty | Host name looked up every 30 s; when it resolves to another IPv4 address, sessions created from then on advertise that one in place of `STELLARR_MEDIA_PUBLIC_IP`. Ignored with `STELLARR_MEDIA_ADVERTISE` |
| `STELLARR_MEDIA_ADVERTISE` | empty | Explicit `ip:port` candidate override list |
| `STELLARR_MEDIA_CONTROL_BIND` / `Rtc:MediaControlUrl` | `127.0.0.1:5200` | Loopback HTTP control API |
| `STELLARR_MEDIA_CONTROL_SECRET` / `Rtc:MediaControlSecret` | empty | Shared bearer token (`/data/stellarr/secrets/media-control-secret`) |
| `STELLARR_MEDIA_LOG` | `info` | `tracing` filter (`info,stellarr_media=debug`) |
