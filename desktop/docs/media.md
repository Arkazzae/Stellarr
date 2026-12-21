# Voice and video on the development branch

The steps below apply to builds from `dev`. See [0.3.0](../releases/0.3.0.md) for the capabilities of the published release. The native client uses the Stellarr SFU over ICE-UDP or ICE-TCP, DTLS-SRTP and mono Opus at 48 kHz. Encrypted direct calls also use SFrame with a separate sender key and counter for each track. They require a current unlocked conversation and a matching participant. A change of key or call identity ends the call.

## Connection fallback

The client prefers UDP. If the call has not connected 350 ms after accepting the SFU answer, the next TCP connectivity checks may open up to two outbound IPv4 connections. The SFU must advertise passive TCP and UDP host candidates at the same IP address and port. The client also works if it cannot bind a local IPv4 UDP socket. Use a media port of 1024 or higher, or 443. A private, carrier-grade NAT or loopback address must match the signalling connection’s remote IP. No inbound TCP listener is needed on the desktop.

TCP carries the same ICE checks, DTLS and protected media using RFC 4571 framing. It does not provide an HTTP proxy tunnel. The client only opens fallback sockets during setup. If a connected call loses its route, rejoin. Each call owns its sockets and cancels them on teardown. Reads, writes and connects time out after 45, 2 and 3 seconds respectively. The frame limit is 2048 bytes. The client queues at most 64 inbound packets and 64 outbound packets per socket. Congested outbound queues drop packets.

### Instance TURN relay

If a join is still waiting after 1.2 seconds, the client requests fresh RTC settings from the signed-in instance over HTTPS. On IPv4 it can open one TURN allocation for the SFU. The configured media hostname must resolve to an approved UDP host candidate in the accepted answer, at the configured media port. The relay URL must use that same host, and the allocated address must have the same IP. The same private address restrictions as ICE-TCP apply. The client never uses participant-supplied relay URLs.

The client prefers TURN over TLS with WebPKI roots and a matching certificate name. If the instance advertises only plain TURN, the client prefers TCP to UDP. It never retries a failed TLS login in cleartext. Use ports 1024 or higher, or 443 for TLS. Only the desktop-to-relay leg can use TCP or TLS. The relay needs UDP access to the SFU. Media encryption and the mute, sharing and key checks are unchanged.

Credentials must identify the signed-in user and have 5–65 minutes left. They are scoped to one join. The client gives configuration and connect/handshake three seconds each and allocation plus permission five seconds. It keeps at most 64 packets per direction, with the same 2048-byte media limit. The relay shuts down on exit, direct route selection or credential expiry. UDP release is best effort. If the call depends on the relay, rejoin when its credential expires (normally one hour). There is no automatic call restart, alternate relay retry or HTTP proxy tunnel.

## Sound and image settings

Open **Głos i obraz** in settings. Wide windows show three tabs. The in-call shortcut Ctrl+Shift+U and narrow windows use a compact panel. Use Tab, Shift+Tab and Enter to navigate. Click a level bar or use the − and + buttons. Escape closes the panel or goes back.

* **Mikrofon** selects the input. The local five-second microphone test reports peak level after manual gain. Calls begin muted. In push-to-talk mode hold the talk key with the app focused. As on the web there is none until you pick one under the voice shortcuts; a plain key is allowed and types as usual while a text field has the keyboard. Releasing the key, a modifier it is held with, or losing focus mutes the microphone. The optional speech gate uses a volume threshold and a 200 ms hold. Higher sensitivity admits quieter sounds. Push-to-talk bypasses the gate.
* **Odsłuch** selects the output. The speaker test plays a short, low-level noise burst. Both device tests require leaving calls first and run locally. Playback volume controls the mix. Natural, Studio and Broadcast adjust other participants’ voices. Changing any of the four equalizer bands or the compressor sets a custom profile.
* **Jakość i obraz** selects the camera and separate capture presets for camera and sharing, up to 1080p30 and 1440p30 respectively. Eco uses 1 Mbps for a 720p15 share. The regular 720p15 preset uses 1.6 Mbps. Resolution and frame rate are encoder targets. Changes apply when starting capture. Opus can choose its own bitrate or use a target from 32 to 256 kbps.

Optional Sonora processing includes four noise suppression levels, AGC2 and AEC3. Echo cancellation uses a copy of the call mix and an estimated render delay. Hardware latency and routing can affect results. Start with headphones if you hear echo.

**Zapisz lokalnie** saves device names, processing, quality and push-to-talk preferences in `stellarr/voice-v1.json` under Windows AppData or the Linux configuration directory. These preferences are shared across desktop logins on the same OS account. The call volume set in an activity's settings is written to the same file at once and on its own; other unsaved changes still wait for **Zapisz lokalnie**. The file contains no permission to start capture. **Domyślne** resets the current settings. Save again to keep that reset.

## Shortcuts and room sounds

**Skróty głosowe** lets you select an action and record a physical chord. Use Backspace to clear a binding, Escape to cancel or **Przywróć domyślne** to reset the draft. Save the draft to your account to activate it. The desktop client reads version 1 bindings at sign-in. The rules are the web's. A chord needs Ctrl, Alt or Meta unless it is a function key F1–F24. Ctrl or Meta with 0, =, −, F, K, L, N, O, P, R, S, T or W, and Ctrl or Meta with Shift and C, D or I, stay with the app and the system. The talk key may also be a single key, but not an arrow, Home, End, Page Up, Page Down, Enter, Escape, Space or Tab without Ctrl, Alt or Meta, and never Caps Lock, Num Lock, Scroll Lock, Print Screen or the menu key. A stored chord that breaks these rules falls back to that action's default. Push-to-talk stops when its own key or a modifier it is held with comes up, or when the window loses focus.

Ctrl+Shift+M opens the panel for the first manual unmute on each seat and microphone. After that it can mute or unmute. Ctrl+Shift+E switches listening off and on while keeping the microphone muted. Ctrl+Shift+H disconnects. The optional camera chord opens the panel, starts a local preview when the panel is open or stops an active camera. Publishing requires **Nadaj obraz**.

Use **Tablica dźwięków** under voice settings or **Dźwięki** in a voice channel. When the board says **Graj na kanale**, pressing a pad plays for the room. Open the pad’s **⋯** menu for a private audition or edits. Type to filter, use Tab or arrow keys to navigate, and press Enter to activate. The slider changes your playback level. A progress line marks the latest local playback of each room sound. **Opcje** opens management, announcement preferences and refresh controls. The server checks the current seat and play permission, then schedules the clip against its RTC clock. The optional cooldown is five seconds. Each listener mixes up to four concurrent clips into local playback. Deafen or **Zatrzymaj u mnie** stops them locally. Volume and arrival audibility are account settings.

**Mój dźwięk wejścia** lets you preview, select or clear an arrival clip from a server you belong to. People on other servers can hear your choice when you join their voice channel. The server limits it to five seconds and throttles repeat arrivals.

Managers can add a file by dropping it into the upload dialog, specifying the name, glyph and trim in milliseconds, then confirming the upload. The whole source file is uploaded. Only the chosen 150–15,000 ms window plays. Use the clip controls to edit, reorder or remove it. The manager menu also controls play permissions and the cooldown. The native decoder accepts mono or stereo WAV PCM, MP3, Vorbis in Ogg, Opus in Ogg or single-track unlaced WebM, and supported AAC streams in ADTS or M4A. Limits are 60 seconds and 8 MiB per file.

## Channel voice messages

Outside a call, open the microphone button with an empty channel draft. The button stays visible but inactive while the draft has text. Choose **Włącz mikrofon i nagraj** to begin. Stop within ten minutes, review the clip locally and choose **Wyślij do #…** to upload it. Escape or focus loss cancels an active recording. The recorder encodes mono Ogg Opus in memory.

Select a voice message to download and play it through the chosen output. Playback supports Ogg Opus and single-track WebM Opus with unlaced blocks, including Chromium MediaRecorder output. It does not need FFmpeg. The limits are 16 MiB and ten minutes. Recording in direct messages, simultaneous playback during calls, seeking and other codecs are unavailable.

## Camera and screen controls

Join a voice channel or a direct call, then select the joined room or the dock's status line to open the call view. Calls start with the microphone muted. Use **Więcej ustawień dźwięku** in the microphone menu to select a microphone, speaker or camera. Changing microphones mutes the new device. Device discovery runs on demand. A device error may require reconnecting. The arrows beside the camera and screen buttons list the presets from 360p at 8 fps up to 1080p at 30 fps for the camera and 1440p at 30 fps for the screen. A new preset applies the next time that capture starts.

* **Podgląd kamery** opens the camera locally. Closing the panel stops a private preview. **Nadaj obraz** becomes available after a frame arrives. It starts a fresh encoder and publishes new frames. The camera and screen can run together. Each has a separate stop button.
* **Udostępnij ekran** opens a confirmation. Check the source and use **Zmień źródło** to cycle available options. **Udostępnij** confirms the current source. Linux portal sharing then asks the system for a fresh selection. Cancelling never switches to another source.
* **Dodaj dźwięk** includes the default audio output when sharing a full desktop or monitor. This is off for each new request and resets when changing source. On Linux, requesting sound restricts the portal to monitors. A window share cannot include sound.
* The stage shows every participant and shared screen at once, laid out as on the web. Tiles keep one size down to 150 px. Past that the stage scrolls. Opening the panel requests the cameras of the tiles on screen. Select a person to give them the stage. The others line up in a strip under it, which **Schowaj osoby** hides. The client remembers that choice at once, in `stellarr/stage-v1.json` beside the voice settings. **Siatka** or Escape returns to the grid. An accent border marks voice activity. The percentage button cycles the focused participant’s playback level. **Pełny ekran** at the right end of the call bar shows the stage in full screen, and Escape restores the window. As on the web, it sits there with cinema and the call's own window after hanging up, and at 920 px and below it moves into **Więcej opcji rozmowy**. The stage's header keeps its name and close button. With a call activity on the stage, the header also has **Tryb kinowy**, which leaves the activity alone on the stage without the row of people. Controls over a picture fade 2.5 seconds after the pointer rests. They stay while one of them has the keyboard.
* A shared screen is received only after you choose **Oglądaj**. It is then watched and takes the stage. One screen is watched at a time. **Siatka** keeps it playing in its tile and **Przestań oglądać** stops it. The watched screen’s sound plays with it. Over the picture, a slider sets the sharer’s volume from 0 to 200 % in steps of 5. It is the same level as in their menu, so it also sets their voice. A screen shared without sound shows **Bez dźwięku** instead. Stopping watching or hiding the stage drops that subscription, its sound included. The expand button on a watched screen shows it alone in full screen, and Escape leaves. A share that ends keeps its tile for three seconds. A picture that stalls keeps its last frame. A picture the media server holds back for your link before any frame has shown says **Obraz wstrzymany: za słabe łącze**, under a camera's name or over a watched screen. For ten seconds after you start watching a screen, it shows that the screen is connecting instead. Your own share's tile shows it as the others see it, decoded from what is sent. **Ukryj podgląd** hides it and stops that decoding, and the tile then says the others still see your screen, with **Pokaż podgląd** to show it again. **Zatrzymaj ekran** on the tile stops the share.
* **Otwórz w osobnym oknie**, right of the full-screen button at the end of the call bar, moves a channel call's stage and call bar into a window of their own. It opens at 1100 × 760, as the web's call window does, and keeps the app's title. The main window goes back to the room. Opening the stage from the main window brings that window to the front, and so do the dock's camera and screen buttons, the camera key and the voice settings, which open there. Closing the voice settings there goes back to the stage. Closing it, the stage's close button there or Escape returns the stage to the main window. The window closes when the call ends. A direct call keeps its stage in the main window, and a bar 920 px wide or less does not offer the button, as on the web. An activity on the stage, or the list of activities opened from that window, brings it back there.
* **Obraz w obrazie**, left of the full-screen button on the focused screen, pins that screen in a small window over the others, 400 × 225 at the bottom right of the screen. On Windows it opens without taking the focus. On macOS and X11 it takes it, and the window you were in asks for it back; on Wayland the compositor decides. Drag it to move it and drag its edges to resize it. Its close button, Escape or the same button on the stage closes it. The pinned screen keeps playing while the window with the stage is minimized or covered. It closes with the stage, when you stop watching or when the share ends. Your own share pins its preview.
* Tab and Shift+Tab move through the stage's controls and every tile that takes a click, and scroll a tile into view when they reach it. Enter activates them. Enter on a tile gives it the stage and moves the keyboard to **Siatka**. Enter there, or Escape, returns to the grid with the keyboard back on that tile. Switches over the picture keep the keyboard after Enter. Right click on a person's tile, or the menu key or Shift+F10 on the tile the keyboard is on, opens that person's menu with their profile and playback volume. The menu closes with the stage or when the person leaves. A screen reader hears the tiles by the same names as on the web, such as **Pokaż na scenie: Ola** or **Oglądaj: Ola (ekran)**. Tiles without a click are read by name, and a direct call reads the other person's name with the call's state. See [screen readers](accessibility.md).
* A direct call has no grid. The other person has the middle: their face, ringed while they speak or while you call them, their name, **Dzwonię…** until they join and then the call time, and the encryption note. Their camera replaces the face once it plays. You are the small tile in the corner, bottom right, or top right over the middle in a window narrower than 768 px. A shared screen takes the middle and the other person moves to the corner above you. The screen's own buttons stay above the corner. Choose the screen to watch it. The call time counts from when this side connected.

**Check for private information before sharing.** Full-desktop capture may show every monitor. System sound can include alerts, other applications and the voices of call participants. Use a separate playback device for the call to avoid echo. Muting the microphone or closing the panel leaves a published stream active. Use **STOP** or Ctrl+Shift+X with the window focused to stop video and system audio. Leaving, losing the seat or losing the encrypted call key also revokes capture.

## Platform setup

Install a trusted FFmpeg build with libvpx and the appropriate capture inputs. See [discovery paths](../packaging/README.md#optional-video-support). The client launches executable paths directly. No shell is involved. It sends VP8 and displays VP8 or VP9 at up to 960 × 540.

| Source | Requirements and behavior |
| --- | --- |
| Linux camera | V4L2, default `/dev/video0` or the selected device. |
| Linux X11 | Direct `x11grab` desktop capture uses `DISPLAY`. Alternatively cycle to the system picker. |
| Linux Wayland | Uses the XDG ScreenCast portal and its desktop backend. Available monitor and window choices depend on the compositor. The client requests one source with no restore token. GStreamer reads the authorized PipeWire remote and passes raw video to FFmpeg. |
| Linux system audio | The optional packaged `stellarr-monitor` helper requires `libpulse.so.0` and PulseAudio or the PipeWire PulseAudio service. It verifies the default output’s monitor before uncorking the recording stream, requests a fixed route and stops if the route changes. |
| Windows camera | Video for Windows device 0 or the selected DirectShow device. |
| Windows screen | FFmpeg `gdigrab` supports desktop capture. Window capture needs a build with numeric `hwnd=` input. Select a visible, titled window. Capture stops if its owner, visibility or title changes. Some protected or minimized applications may return blank frames. |
| Windows system audio | WASAPI loopback of the default render device. No additional capture driver is required for loopback. |

For a typical Ubuntu desktop with an installed portal backend, the video tools are available through the following command.

```sh
sudo apt-get install ffmpeg gstreamer1.0-tools gstreamer1.0-plugins-base gstreamer1.0-pipewire xdg-desktop-portal
```

The default portal producer is `/usr/bin/gst-launch-1.0`. Set `STELLARR_GST_LAUNCH` to an absolute path for another trusted installation. For source builds, build `stellarr-monitor` alongside `stellarr-desktop` as described in [packaging](../packaging/README.md#linux). The Linux client requires an ELF helper next to its executable with the same owner, no symlink, no set-ID bits and no write access for group or others.

## Limits and checks

Up to six remote streams are received at a time, including at most one screen. The watched screen comes first, then the camera on the stage, then the cameras of tiles on screen. Smaller cameras request the SFU thumbnail layer. The client drops subscriptions for tiles scrolled out of view, when the panel closes and on OS occlusion notifications. A pinned screen stays subscribed while the stage is hidden. A stalled video retries independently. System audio captures the default output as a whole. It cannot isolate an application. Screen and camera encoding use software codecs. Some static portal sources may time out if the compositor stops delivering frames.

From `desktop/`, run the hardware-free checks with a recent Node.js for web interop, FFmpeg and the Linux GStreamer packages above.

```sh
cargo test --locked -p stellarr-client -p stellarr-demo --lib voice
cargo test --locked -p stellarr-client --lib synthetic_video -- --ignored --nocapture
```

The loopback transport tests start the repository SFU with disposable credentials and exercise UDP preference and blocked UDP with SFrame. The TURN tests block both direct paths and use disposable local turn-server-proto relays over TCP, UDP and TLS. They verify bidirectional encrypted silence, allocation teardown and rejection of untrusted or misnamed certificates. These checks use synthetic frames and silent samples, including concurrent camera, screen, microphone and display-audio tracks over the real SFU core with three channel peers and two encrypted peers. They cover consent, stop, stale previews, portal format conversion on Linux and encrypted media. Real device permissions, desktop portal dialogs, window capture, physical loopback and live browser calls still require on-device validation.

### Chromium loopback check

Install the locked Playwright dependency in `media/smoke` with `npm ci`. Point `STELLARR_SMOKE_BROWSER` at a local Chromium executable, or use Playwright's installed headless Chromium. From `desktop`, run:

```sh
cargo test --locked -p stellarr-client --lib chromium_stage -- --ignored --nocapture
```

The test connects an isolated headless page and the native peer through the production SFU core. It verifies two rendered Rust videos in Chromium, two distinct decoded browser canvases in Rust, an empty subscription list, resubscription, and the camera continuing after the browser stops its screen. Signalling uses pipes and browser media travels on loopback. This tests WebRTC interoperability independently of login, the app hub, sound devices and encryption. The separate synthetic SFU and revocation tests cover SFrame and the dedicated socket.
