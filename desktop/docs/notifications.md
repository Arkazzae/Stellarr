# Desktop alerts and startup

Open the account preferences while signed in. Incoming call popups, mention popups, message sounds, mentions-only sounds, the ringtone and channel mutes use the signed-in account's preferences. Startup is a separate setting for this installation. The existing email and push switches are account preferences. The desktop client does not register a browser push subscription, wake after exit or sign in automatically.

Only live channel posts can produce message alerts. History, edits, DMs and the user's own posts do not. Muted channels stay silent. A direct mention follows the transcript parser. Group mentions require server flags and an offline reader is excluded from @here. Integrations cannot mention anyone. Other posts outside the open channel can play a sound when mentions-only is off. Sounds use local output and can be unavailable during another voice session.

An unfocused or hidden window can show a mention. A hidden or minimized window can show an incoming DM call. System alerts use fixed text only. Clicking brings the app forward where the window manager permits and opens the destination if it is still accessible. A private draft, active dialog or security check can prevent navigation. The in-app banner opens the DM or declines the call. Answering remains in the DM and requires its normal encryption checks.

The newest mention replaces the previous one. Bursts within 500 ms are combined. Calls have a separate slot. Signing out, reconnecting or replacing the server scene invalidates old callbacks. A notification daemon, focus mode or system policy can suppress alerts. The inbox and in-app call UI remain available. Native popups and audio need verification on a real user desktop. Mock and rendering tests do not establish OS delivery.

## Operating system integration

- Windows uses WinRT with the same Stellarr.Desktop identity for the installer and portable executable. On the first eligible alert, the app registers the display name under HKCU\Software\Classes\AppUserModelId\Stellarr.Desktop if absent. This shared display name persists after exit and uninstall. A conflicting name or disabled notification permission prevents delivery. Startup uses the StellarrDesktop value in the current user's Run key.
- Linux uses the session bus and org.freedesktop.Notifications. Clicks depend on default-action support in the desktop environment. Startup writes stellarr-desktop.desktop under the user's XDG autostart directory. The AppImage uses the external APPIMAGE path, not its temporary mount.
- Disable startup before moving or removing the executable. The client refuses to overwrite a different installation's startup entry. System startup managers can independently disable a registered entry.

To render a 320 × 300 offline banner fixture, set STELLARR_NOTICE_FIXTURE to a disposable .ppm path and run `cargo test --locked -p stellarr-demo --lib incoming_call_banner`. The test uses a detached controller and simulated occupancy. It sends no system notifications and does not join any call.
