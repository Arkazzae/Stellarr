# Voice and video on the development branch

The steps below apply to builds from `dev`. See [0.3.0](../releases/0.3.0.md) for the capabilities of the published release. The native client uses the Stellarr SFU over UDP, DTLS-SRTP and mono Opus at 48 kHz. Encrypted direct calls also use SFrame with a separate sender key and counter for each track. They require a current unlocked conversation and a matching participant. A change of key or call identity ends the call.

## Camera and screen controls

Join a voice channel or a direct call, then open **A/V**. Calls start with the microphone muted. Use **Urządzenia** to select a microphone, speaker or camera. Changing microphones mutes the new device. Device discovery runs on demand. A device error may require reconnecting. Use the quality button when idle to cycle through 540p at 12 fps, 720p at 15 fps and 360p at 8 fps.

* **Podgląd kamery** opens the camera locally. Closing the panel stops a private preview. **Nadaj obraz** becomes available after a frame arrives. It starts a fresh encoder and publishes new frames. You can see your camera inset while watching another person.
* **Pokaż ekran…** opens a confirmation. Check the source and use **Zmień źródło** to cycle available options. **Udostępnij** confirms the current source. Linux portal sharing then asks the system for a fresh selection. Cancelling never switches to another source.
* **Dodaj dźwięk** includes the default audio output when sharing a full desktop or monitor. This is off for each new request and resets when changing source. On Linux, requesting sound restricts the portal to monitors. A window share cannot include sound.
* **Oglądaj** opens one remote stream. **Dźwięk ekranu** enables the selected screen’s audio if available. **Wycisz ekran** disables it. Changing streams or closing the panel drops that subscription.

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

One local camera or screen and one remote video are supported at a time. System audio captures the default output as a whole. It cannot isolate an application. Screen and camera encoding use software codecs. There is no TURN or TCP relay fallback, microphone echo cancellation, automatic level control or noise suppression. Some static portal sources may time out if the compositor stops delivering frames.

From `desktop/`, run the hardware-free checks with a recent Node.js for web interop, FFmpeg and the Linux GStreamer packages above.

```sh
cargo test --locked -p stellarr-client -p stellarr-demo --lib voice
cargo test --locked -p stellarr-client --lib synthetic_video -- --ignored --nocapture
```

These checks use synthetic frames and silent samples, including separate microphone and display-audio tracks over the real SFU core. They cover consent, stop, stale previews, portal format conversion on Linux and encrypted media. Real device permissions, desktop portal dialogs, window capture, physical loopback and live browser calls still require on-device validation.
