# Stellarr Desktop

Stellarr Desktop is a native Rust client for Stellarr servers. Its interface uses the same scene code for the desktop window, snapshots and rendering benchmarks. The window uses winit and wgpu. There is no embedded browser.

See the [0.3.0 release notes](releases/0.3.0.md) for changes since [0.2.0](releases/0.2.0.md) and the [installation guide](packaging/README.md) for Linux x64 and Windows x64 downloads, checksums and packaging.

See the [development handoff dated 20 December 2026](DEVELOPMENT.md) for verified changes on `dev`, remaining gaps and test results (in Polish).

## Run from source

Use stable Rust and Cargo in `desktop/`. A graphical session and a compatible graphics driver are required for the window. Install a C/C++ toolchain and CMake for native dependencies. On Linux, install pkg-config and the ALSA and Opus development packages (`libasound2-dev` and `libopus-dev` on Ubuntu). On Windows, use the x64 MSVC toolchain and the Windows SDK. If CMake 4 rejects the bundled Opus project's policy version, set `CMAKE_POLICY_VERSION_MINIMUM=3.5` in the build environment.

```sh
cargo run --release --locked -p stellarr-desktop
```

On macOS with Homebrew Opus, set `OPUS_LIB_DIR` to the installation prefix, for example `OPUS_LIB_DIR=/opt/homebrew/opt/opus` on Apple silicon. The published packages target Linux and Windows.

## Sign in or try Demo

Use the language selector at sign-in to switch between Polish, English and German. After sign-in, choose a language under **Język** (**Language** or **Sprache**) in the user settings to save it to your account immediately. Signing out restores the language you selected at sign-in. This guide uses the Polish button names. Server and channel names, messages and user input retain their original wording.

Enter an instance origin such as `https://chat.example.org` without a path. The app accepts HTTP only for loopback development. Confirm the origin before entering credentials or an invitation. You can sign in or switch to a server with no readable text channel. Choose **Znajomi** to open friends and direct messages or **Serwer** for server settings and discovery. Open the sidebar for available voice channels and account settings. The composer appears only in a readable text channel.

- **Zaloguj się** submits your login or email and password. If challenged, select an available method, enter the authenticator, email or recovery code, then choose **Potwierdź kod**. **Wyślij kod e-mailem** requests an email code when supported.
- **SSO w przeglądarce** opens the default browser for approval on supported instances. Check the instance and approve only a request you just started. Return to the app to continue.
- **Klucz dostępu** starts passwordless sign-in or completes a second step on supported HTTPS instances. Confirm the full instance address before using a credential. Windows uses the native WebAuthn prompt. Linux requires libfido2 1.10 or later and a single attached FIDO2 security key. See the [passkey guide](docs/passkeys.md) for setup, limits and tests.
- **Załóż konto** opens registration. Enter your email, display name and invitation code or same-instance invite link. If you are setting up an empty instance, choose **Pierwsze konto** and use the operator’s setup code instead. Select **Dalej**, enter a username and password, check the instance and submit. The first owner gets the default server template.
- **Nie pamiętam hasła** requests a password reset email. Delivery depends on server configuration. Choose **Mam link** if you already have the link. Paste the same-instance reset link or its token, enter a new password and choose **Zmień hasło**. Sign in again after resetting.
- If the server requires MFA enrollment, choose **Użyj aplikacji TOTP** and enter both lines of the displayed key in your authenticator as one key. Alternatively, request an email code or choose **Dodaj klucz dostępu** when offered. Complete verification, then save the single-use backup codes securely. Each numbered code spans two lines. Advance to the second page and acknowledge only when you have saved them all.
- **Demo** opens four local channels with sample members and history. Escape closes an open panel or message action, then returns from Demo to sign-in. Demo does not exercise server features.

Use Tab and Shift+Tab to move between controls and Enter to activate the focused control. Escape dismisses dialogs. In narrow windows, use the menu button to open the server rail and channel list.

## Use text channels

- **Navigate.** Select a server and a text channel. Click a group heading to collapse or expand it. The members button opens the roster and presence. Select a face to open a profile. Right-click a roster row, a message author or a voice participant in the rail to open the [member menu](docs/profiles.md#member-menu). On a focused roster row, the menu key or Shift+F10 opens it too. The dots button at the end of each roster row opens the same menu on touch screens. Choose your name at the bottom of the rail to edit the account or sign out. The four-square button opens the server directory. Unread counts use server read markers, available channel history and live updates. Counts can miss unread messages outside the loaded 1,000-row window. Badges display up to 99. The channel on screen shows no count. A channel opens at its newest message. **Nowe wiadomości** marks the first block posted by someone else since you last left it. Leaving a connected channel marks it read through its newest loaded message and sends a read receipt.
- **Compose.** Enter sends, Shift+Enter adds a line. Click to position the caret, drag to select, or hold Shift while moving with the arrow keys. Use Ctrl+A, C, X or V for selection and clipboard operations. On macOS use Command. The composer supports multiline paste and IME preedit. Sending the same failed message again in that channel reuses its client ID when the text and target match.
- **Format.** Use the formatting button or Ctrl+B for bold, Ctrl+I for italic, Ctrl+Shift+S for strikethrough and Ctrl+E for inline code. Use Command on macOS. Styling applies to inline spans. System fonts supplement the bundled Outfit masks. Glyphs and emoji depend on local fonts, and full paragraph bidirectional layout is unavailable.
- **Read.** Scroll with the wheel or Page Up and Page Down. Older pages load as you approach the top, and **Starsze** requests one directly. The view stays put as messages arrive or older pages load. Away from the end, a round arrow at the bottom returns to the newest message. It changes to **Nowe wiadomości** once something arrives below. A search result, a pinned message or the line above a reply moves the transcript to that message and highlights it briefly. Up to five older pages load first if needed. The panel button beside the bell opens the channel panel with **Szukaj**, **Przypięte**, **Multimedia**, **Linki** and **Wątki** tabs. It reopens the last tab and keeps the query. At 1280 px and wider it docks beside the conversation. Narrower windows show it as a drawer over the room. Search covers messages, file names and links in this channel. It starts after two characters and a short pause, or at once with Enter. Use **Pokaż starsze wyniki** for older results. A docked panel stays open after a jump; the drawer closes. Pictures open the gallery, files download and links ask for confirmation. Hover over a pinned message to unpin it. In the panel, Left and Right switch tabs, Up and Down move through results and Escape closes it. Deleted messages leave the lists at once, and the panel closes if you lose access to the channel. Ctrl+F still searches only the loaded messages. Indexed results, pinned messages and threads can extend beyond the loaded transcript.
- **Act on a message.** Hover over its row to reply, copy or toggle a heart. You can edit or delete your own messages. The more menu offers reactions, including server shortcodes, thread replies, pinning and attachment downloads. With developer mode on, it also offers **Kopiuj identyfikator** for the message ID. Access depends on server permissions.
- **Poll.** Choose **+ → Utwórz ankietę**. Enter the question and two to ten answers, choose a duration from one hour to one week and set whether several answers are allowed. Select **Opublikuj ankietę**. Use the message menu to vote, withdraw a vote or end your own poll. Choose **Głosy** beside an answer to page through its voters, including after the poll closes.
- **Attach.** Choose **+ → Wybierz pliki z komputera** or drop a file on the window. Check the channel, add an optional caption and confirm. Press Escape to cancel an active transfer. Once the message request starts, cancellation is unavailable. If confirmation is lost, choose **Ponów tę samą wiadomość** to retry the same submission without uploading the file again. Use **+ Dodaj pliki** to add more files or remove individual entries before sending. A channel post accepts up to ten distinct nonempty regular files, each up to 64 MiB. Files upload one at a time. Cancelling before submission can leave unreferenced uploads on the server. The server validates media types and can enforce a lower limit. Image and avatar previews use same-instance assets with a 4 MiB download cap. Inline thumbnails are still images.
- **View images.** Click a channel image, a plain DM image, a channel or profile avatar, or the picture button beside a server shortcode in the emoji picker. The gallery loads only authenticated images from this instance. Use Left and Right for the previous and next images, wheel or Up and Down to zoom, drag to pan, Home or the percentage button to fit, and Escape to close. **Zapisz** fetches the original again, checks that its SHA-256 digest matches the displayed file and writes to `Downloads`.
- **Send a channel GIF.** Choose **GIF** next to emoji to browse trending results or search. Selecting a tile sends the link immediately and keeps your draft. See [channel GIFs](docs/gifs.md) for provider requests, privacy and preview limits.
- **Play GIF and WebP.** Choose play or press Enter to animate. Playback starts paused, pauses on focus loss and stays off with **Konto → Ogranicz ruch**. The gallery accepts files up to 16 MiB and 24 megapixels, with a tighter 4 megapixel canvas limit for GIF and animated WebP. It scales still images to fit 1920 × 1600 and animations to 768 × 768. Large animations can show only the first frame. Playback uses up to 96 frames, 16 MiB of retained frame pixels and about 15 frames per second.
- **Download.** Choose **Pobierz** on a file in the message menu. The app saves a uniquely named file under `Downloads` in your home directory, with a 64 MiB limit. It does not open files automatically. Check the source before opening a download.
- **Bots.** Choose **+ → Polecenia botów**. Select a command, fill in required options and submit. For a pending result, select **Sprawdź wynik**. Arguments are sent to the installed bot via your instance. Only submit information you intend to share with it.

## Inbox, schedules and events

Open the channel **+** menu. The header bell also opens the inbox. A scheduled channel message opens a calendar with the message, a month grid and a time field. Weeks start on Monday. Click a day or use the arrow keys, Page Up and Page Down. Type the time as `H:MM`, or press Up and Down to move it by 15 minutes. It starts at 9:00 tomorrow. A message can go out from one minute to 30 days ahead. Earlier and later days are dimmed and the note under the field explains a refused time. Times use the system time zone shown below the field. Restart after changing your OS time zone. If the system zone cannot be identified, the app uses UTC. On a clock change, a time skipped by the change moves past the gap and a repeated hour means its first occurrence.

Direct messages still take times as text: `YYYY-MM-DD HH:MM` in the displayed zone. Append ` UTC` to enter an absolute UTC time. For a repeated hour, append ` #1` for the first occurrence or ` #2` for the second. For example, `2026-10-25 02:30 #2` in `Europe/Warsaw` means 01:30 UTC.

- **Powiadomienia** opens the inbox. Read individual entries, load older pages, mark all as read or confirm removal of a single entry. Depending on the target, open the event or an available channel, or review an invitation before joining.
- **Zaplanowane wiadomości** lists messages for this channel. Write or edit a message and save its delivery time. For files, open the attachment sheet first, choose the files, add an optional caption, pick the time and select **Zaplanuj**. Cancel the transfer before the final request if needed. Editing the scheduled text or time keeps the files. To replace them, cancel the item and create another. **Wyślij zapisaną wersję teraz** sends the previously saved version immediately. Save edits first. **Usuń z kolejki** cancels delivery.
- Open **Wszystkie serwery i rozmowy** from the channel queue or **Wszystkie zaplanowane wiadomości** from the inbox to see [your account queue and live updates](docs/live-agenda.md). Check the destination before confirming a send or removal.
- **Wydarzenia** lets you view events, sign up or withdraw. Select **Uczestnicy i lista oczekujących** for signups and waitlist positions. **+ Utwórz wydarzenie** and **Edytuj wydarzenie** open a form with the name, a voice channel or another place, the day, start and end times, a description, seats, repeat and an optional announcement channel. Choose the day from a month grid up to a year ahead. Times use the system time zone, and Up and Down move them by 15 minutes. An end at or before the start falls on the next day. Outside voice channels an end is required. A limit allows 1 to 999 seats. A new event created from the channel's **+** menu is announced in that channel unless you choose otherwise. A new time is saved with the system zone, which also sets recurrence across clock changes. An edit that keeps the time keeps the event's zone and can be saved while the event runs.

Creators and managers can edit or cancel an event. Cancelling a series affects future dates. The client checks the occurrence and revision again before submitting. If either changed, reopen the event before retrying. The API does not offer an atomic revision check.
- **Aktywności · dla mnie** opens the activity picker, laid out as on the web. Your own activity opens in a window you can move, resize, enlarge, hide or show full screen. An activity in a voice channel takes the room, with the host's controls under it. Join a running quiz in one click. Cards the desktop cannot run say why. See the [native activities guide](docs/activities.md) for supported packages and controls. The desktop client does not execute downloaded scripts.

## Direct messages and encryption

Choose the speech bubble at the top of the server rail to open **Znajomi**. The tabs **W sieci**, **Wszyscy**, **Oczekujące** and **Zablokowani** list friends, requests and blocked accounts. Arrow keys, Home and End move between tabs. The search field filters friends and blocked accounts but not requests. A friend's row opens a message or starts a call. Below 768 px the call moves into the row's ⋯ menu. The menu also removes or blocks the friend after a confirmation. Requests show when they were sent. **Dodaj znajomego** sends an invitation by username and says whether it was sent, is already waiting or was refused. From 1200 px, friends who are online appear in a column on the right. Click a person to see their profile, in that column or as a drawer on narrower windows. A conversation's header shows the person's face, name, a lock when it is encrypted, and their presence and status. Its pill bar holds the call, plus a decline button while they are calling you, and the profile button. The profile shows beside the chat from 1024 px and opens by default from 1440 px. On narrower windows the face, the name or the profile button opens it as a drawer. The encryption controls below sit at the top of the profile's actions. Escape or **Znajomi** in the rail returns to the lists. Use the list button on narrow windows to reach recent conversations and servers.

**Bez E2EE** means the server can read message content and files. Use the paperclip or drop up to ten regular files. Check each filename and click its × to remove it. Escape removes the last file. Click the send arrow when ready. Select **Pobierz** to save an attachment. Plain messages support inline image previews. The smiley button inserts a Unicode emoji or server shortcode. Search by Polish or English keywords. System fonts determine which glyphs appear. Custom server entries appear as shortcodes. Use their picture button to view the image before inserting the shortcode.

To schedule a plain DM, prepare text or attach files, choose the clock beside the composer and select **Zaplanuj bieżący szkic**. Enter the delivery time as described above. Reopen the clock to edit or cancel a delivery. **Wyślij teraz** sends the saved version after confirmation. If the server reply is lost, check the queue before submitting again. Encrypted conversations cannot be scheduled.

1. In the profile, turn on **Szyfrowanie end-to-end** to request encryption, or to accept a request. With the profile closed, **Potwierdź** in place of the composer also accepts. If the account needs a key, save the displayed recovery code privately before choosing **Zapisano kod**. Both participants must agree. Earlier plaintext messages stay plaintext.
2. In the locked conversation, enter the 64-hex-digit recovery code and select **Odblokuj**. Spaces and hyphens are accepted. This code is separate from MFA backup codes. Failed attempts count against the server’s backup limit. Avoid guessing. The client refuses to use the last remaining attempt.
3. Choose **Kod bezpieczeństwa** in the profile and compare all 60 digits with your contact over another trusted channel. Choose **Kody zgodne** only after they match. Stop if a code changes unexpectedly. The comparison is local to this session. The client does not store a permanent trust record. Recheck after signing in or switching servers.
4. Type a message or attach up to ten regular files in an unlocked conversation. Each file has its own encryption key inside the encrypted message. The client accepts up to 64 MiB per encrypted file, subject to server policy. Escape cancels the transfer until the final message submission or completed file save.
5. Choose **Podgląd** to authenticate and open an encrypted PNG, JPEG, GIF or WebP of up to 16 MiB in memory. Escape closes the gallery. Use **Pobierz** in the message to save an authenticated file to `Downloads`. Locking the conversation closes the preview. It does not remove previously saved files.

If a send loses its acknowledgement, check the conversation and press Send again only if needed. Retrying an unchanged draft in the same unlocked session reuses the upload IDs and encrypted payload. Editing the draft, changing the file list or locking the conversation can require a new upload. See [account changes and reconnects](docs/direct-security.md) for when the client locks a conversation.

The first unlock can create a conversation key. To rotate it, reopen the conversation to lock it, choose **Nowy klucz rozmowy** in the profile and unlock again. When notified of a remote rotation or account key change, the client locks the conversation, hides decrypted messages and ends the encrypted call. Unlock again and verify the safety code before continuing. If a session’s saved peer key changes, use **Kod bezpieczeństwa** in the locked conversation and confirm only after comparing the new code with your contact. The client checks the directory again before accepting the change.

- Turning the switch off requests confirmation to turn off encryption, or cancels your outstanding request. **Odmów szyfrowania** declines your contact's request. If your contact switches off encryption while you are connected, choose **Zdecyduj** in place of the composer, or the matching row in the profile, and confirm **Zezwól bez E2EE** before sending plaintext. The server can read subsequent plaintext messages.
- **Historia E2EE** in the profile of a plain conversation opens previously encrypted messages after switch-off. Enter the recovery code. This read-only mode also supports image previews and file downloads. Reopen the conversation to lock it. The client checks up to 4,096 key epochs. Old messages need a matching current or archived account key. Older v2 messages may also need a previous peer key. The session keeps up to 16 peer keys per contact in memory, including the current key.
- **Kopia E2EE** in the DM list replaces the recovery code. Leave calls and screen sharing first. Enter the current code, save the new one privately and confirm with your account password when applicable. Retain both codes until the server confirms the change. A fresh sign-in may be necessary. Registering this session as an encryption device can invalidate conversation keys.
- For a legacy backup, enter the six-digit PIN under **Kopia E2EE**. Choose **Przenieś klucze** only if you intend to change your encryption identity and revoke other encryption devices. The new backup includes the old private key for history. Compare safety codes again. Keep a working device and a private copy of the new recovery code. Desktop cannot replace a lost backup without proof of the old key.

## Voice and video

Select a speaker-marked channel or use **Zadzwoń** in an eligible DM. For an incoming call, open **DM**, find the conversation marked **Dzwoni** and choose **Odbierz** or **Odrzuć**. Calls start muted. Allow OS microphone access and check the voice bar before speaking. Deafening mutes your microphone. Enable it separately after restoring playback. Opening the DM panel from a server room mutes the microphone and stops outbound video.

For encrypted calls, **unlock the current v2 conversation key before calling or answering**. The client rechecks the key directory and waits for the expected peer to confirm the same encryption mode. Media travels over DTLS-SRTP through the Stellarr media server. Encrypted calls additionally protect each audio, camera and screen track with SFrame. A locked or changed key never triggers a plaintext retry. Keep the conversation open. Closing or refreshing it, changing keys, or changing the peer or track identity can end the call. Unlock again and redial. There is no mid-call key rotation or support for calling with older keys.

Open **A/V** for device and video controls. Use Tab, Enter and Escape to move, activate and return. **Urządzenia** cycles among available microphones, playback devices and cameras. Switching microphones mutes the new input. Use **Zapisz lokalnie** in voice settings to keep device choices across sessions. If a device disappears, check OS settings and reconnect. Audio uses mono Opus at 48 kHz. Use headphones to limit echo.

Choose **Podgląd kamery** for a private preview, then **Nadaj obraz** to publish. **Pokaż ekran…** opens the share confirmation. Check the source before sharing. A full desktop can expose private messages, credentials and notifications. **Dodaj dźwięk** optionally includes the default output of the entire system, including other applications and potentially this call. Microphone mute does not stop that audio. Use **STOP** to end capture.

The call stage shows every participant and shared screen at once and scrolls when tiles reach 150 px. Select a person to give them the stage, with the others in a strip under it. **Oglądaj** watches a shared screen and gives it the stage. **Siatka** returns to the grid and **Przestań oglądać** stops the screen. **Dźwięk ekranu** opts into the watched screen’s audio. In a direct call the other person fills the stage with the call time, and you sit in the corner. Closing the panel stops viewing and ends private preview. A published camera and shared screen can run together and remain active until stopped. See the [media guide](docs/media.md) for privacy, source selection, quality and platform details.

| Shortcut with the window focused | Action |
| --- | --- |
| Ctrl+Shift+M | Toggle microphone after first manual activation |
| Ctrl+Shift+E | Toggle deafen and mute microphone |
| Ctrl+Shift+H | Leave call |
| F8 | Hold to talk in push-to-talk mode |
| Ctrl+Shift+U | Open A/V controls |
| Ctrl+Shift+X | Stop outbound video and shared system audio |

These focused-window defaults can be customized under **Głos i obraz → Skróty głosowe**. The first unmute for each call and microphone requires the visible microphone button. Ctrl+Shift+X and Ctrl+Shift+U remain fixed. The voice strip remains available above private conversations, settings and in-app file dialogs.

**Video requires a separately installed FFmpeg executable** with libvpx and the appropriate capture drivers. Packages do not bundle or download it. For discovery paths and driver requirements see [video setup](packaging/README.md#optional-video-support). Linux portal sharing also uses PipeWire and GStreamer. Voice and text work without FFmpeg. Media prefers UDP and can fall back to direct IPv4 ICE-TCP, then to the instance’s TURN relay during setup. See [connection fallback](docs/media.md#connection-fallback).

## Settings and moderation

Choose the gear beside your account at the bottom of the channel list. The user settings list the web client's twelve panes in two groups, **Konto** and **Aplikacja**, with **Wyloguj się** at the bottom. The gear opens **Profil**: a card showing how others see you, then your display name, pronouns and bio. The fields count characters the way the server does and stop at its limits of 64, 32 and 2000. The bio toolbar adds bold, italic and links around the selection. Click the banner or avatar to choose a picture, and remove one from the row under the card. Both open a confirmation above the settings and return to the profile when done. Typed changes save together from the bar at the bottom. Until you save them or choose **Przywróć**, the bar keeps the settings open. A profile save leaves your custom status as it is. Choose the account wallpaper under **Wygląd**. **Prywatność**, **Powiadomienia**, **Dźwięki** and **Zaawansowane** hold the account's switches. Each switch saves on its own and shows the new value while it saves. If the server refuses the change, the switch goes back and the reason appears under its row. **Prywatność** also lists the people you blocked, each with **Odblokuj**, and shows the GIPHY switch when the server uses GIPHY. On Windows and Linux, **Zaawansowane** sets whether the app starts with the system. Its **Tryb dewelopera** adds **Kopiuj identyfikator** to the member menu. During a call, **Dźwięki** changes the soundboard volume in steps of 5, **Głos i wideo** switches the microphone, speakers, camera and video quality, and **Skróty klawiszowe** shows the voice shortcuts. Choose a shortcut to change it. **Logowanie i bezpieczeństwo**, **Sesje i urządzenia**, **Szyfrowanie**, muted channels, the soundboard and the full voice panel open their dialogs from a row. Escape closes that dialog and returns to the settings. Encryption rows open the conversation list and close the settings. **Wygląd** previews six palettes, a six-digit hex accent, high contrast, message size and spacing. Select dark, light or system mode. Choose **Zapisz** to sync these settings to the account or Escape to cancel. An unsaved preview keeps **Wygląd** open until you save it or press Escape. The native renderer uses 14, 15 and 16 pixel message masks. Choose **Kopiuj** to create a [custom palette](docs/custom-themes.md) from a preset. Edit individual colors or paste supported CSS variables into **Kolory CSS**. The sidebar button collapses the settings rail. Below 768 pixels the panes become a row of tabs under the title.

**Konto** edits the display name, custom status, bio and pronouns and saves account preferences on the server. Use its privacy switches to control direct messages, friend requests and presence across clients. Review blocked users under **Znajomi → Zablokowani**. Configure [desktop alerts and startup](docs/notifications.md) for live channel mentions, sounds and incoming calls. Startup applies to this installation. Email and push preferences alone do not enable a delivery service.

Under **Konto**, select or remove a PNG, JPEG, GIF or WebP avatar (up to 4 MiB), banner or private wallpaper (up to 8 MiB each). Public avatars and banners keep the original file, so strip location data before uploading. Desktop converts the first frame of a wallpaper up to 32 megapixels to a JPEG with a maximum side of 2560 pixels before upload. The private wallpaper syncs to your account. In **Wygląd → Tapeta konta**, adjust shade and blur, preview the result, then choose **Zapisz**. Desktop keeps scaled wallpaper layers in memory only. It adds a tint for text legibility and hides the wallpaper in high contrast mode and while sharing the screen through Stellarr.

Choose **Bezpieczeństwo** to review sign-in methods, remaining backup codes, trusted devices and sessions. Stop screen sharing before opening this pane. Check the device, network address and time before confirming a revocation. Finish pending transfers and sends, send or save drafts elsewhere and leave calls before changing a password, changing MFA or repeating verification. These actions can reload chat.

- **Historia zabezpieczeń** shows recent security activity. Choose **Ponownie potwierdź MFA** if a sensitive change requires a fresh check. After verification, repeat the change manually. Desktop clears submitted credentials.
- **Zmień hasło** asks for your current password. If you have none, use **Ustaw pierwsze hasło** after a recent sign-in or MFA check.
- **Zmień e-mail** requests a confirmation message. Stay signed in and paste the full link from your own mailbox into **Potwierdź link z poczty**. Desktop checks the server address and confirmation path. Keep the link private and clear it from your clipboard.
- Check the provider and date before unlinking an identity. Keep another sign-in method. Linking and reauthentication through an external provider require the same browser session that started the operation, so complete those steps in the web client.
- Choose **Dodaj metodę MFA** to enroll. Choose **Dodaj klucz dostępu** for a passkey.
- Choose **Zastąp kody zapasowe** and confirm to invalidate the previous set immediately. Save both pages of new codes privately before acknowledging.
- Choose **Usuń MFA** next to a TOTP, email or passkey method and check the method name and identifier before confirming. Passkey removal here leaves the credential on the authenticator. Removal ends other sessions and revokes trusted devices. Removing the last method invalidates all backup codes. Server policy can require retaining a method.

Choose **Serwer → Serwery · znajdź lub utwórz** in settings or the channel **+** menu to browse public servers, join by invite code or create a private server. Choose a server from the updated rail to switch.

Choose the pencil button in the rail header or **Serwer** in settings to open **Ustawienia serwera**. The side panel lists only the panes your permissions can use, in the web's groups: **Serwer** (Przegląd, Kanały, Emoji, Soundboard), **Ludzie** (Członkowie, Role, Zaproszenia, Bany, Dziennik zdarzeń) and, for the owner, **Integracje** (Webhooki, Boty). A member who cannot manage anything gets the account and server list instead. Under 768 px the dialog fills the window and the panes become a strip of tabs.

Typed changes to the server profile and in the role editor wait in a bar at the bottom of the pane. Choose **Zapisz zmiany** or **Przywróć**. Until then the dialog holds pane switches and closing. Removing members, roles, invite links, emoji and sounds, banning, lifting bans and uploading images ask for confirmation first. Check invite destinations before sharing. Role assignment replaces the member's role selection. Ownership transfer, webhooks, bots, channel order and the sound editor open their list dialogs over the panel. If your access changes while the panel is open, it moves to a pane you can still use or closes. The server checks every change again and may require fresh authentication.

**Edytuj** beside a channel or section in **Kanały** opens **Ustawienia kanału** or **Ustawienia sekcji** in the same panel; closing it returns to the channel list. Someone who manages channels gets **Przegląd** (name, topic and slow mode for a text channel, the person limit for a voice one, when a quiet channel leaves the rail), **Uprawnienia** (each role's exceptions: inherit, allow or deny) and **Usuń kanał** or **Usuń sekcję** at the foot. Only an empty section can be deleted. **Powiadomienia** mutes a text channel for you; the switch saves at once. If the channel or section is deleted elsewhere while it is open, the panel closes and says so.

**Nowy kanał** shows the rail as it is with the new row where the channel will sit. Its mark switches between text and voice, the **+** beside another caption moves it there and Enter creates it under the name the rail will show. **Nowa sekcja** names the new section under the others.

Deleting a channel reloads the server. Finish sends and clear drafts first. The sidebar refreshes from the server when you create, rename or reorder channels. The settings panel also offers a paged audit trail and permission overrides for channels and sections. Select a channel or section under **Uprawnienia**. Choose a role or open **Uprawnienia osób** and select a member by username. Check the target in the editor title. Cycle each permission through inherit, allow and deny, then choose **Zapisz**. Saving with every permission inherited clears that override. The server checks role hierarchy and can require fresh authentication.

In settings, choose **+ Nowa sekcja** to create a section. Select an existing section to rename it or move it above or below the named neighbor. If the list changes, reopen settings before trying again. Only empty sections can be deleted. Choose **Usuń pustą sekcję…**, check the section name and confirm. The sidebar updates after section changes.

- **Kolejność i sekcje kanałów** moves a channel within its group or to the end of another section. Review inherited access before confirming a section change.
- **Uczestnicy rozmów** lists other participants. Confirm the person and room to disconnect someone or move them to another voice channel.
- **Aktywne zaproszenia → Zaproś znajomych…** sends an inbox invitation to a friend. Existing members are marked.
- **Ikona i emoji serwera** accepts PNG, JPEG, GIF and WebP files. Icons can be up to 4 MiB and emoji up to 512 KiB. Check the filename before sharing the image with members.
- **Domyślne powiadomienia serwera** changes the server defaults. For personal channel mutes, choose **Mój profil i preferencje → Moje wyciszenia kanałów**.

### Server owner

Open **Właściciel · boty i webhooki** to review installations, bot versions, operators and text channel grants. The [bot and webhook guide](docs/bots.md) covers installation and removal. Incoming webhook URLs are available for one explicit copy immediately after creation or rotation. Stop sharing your screen first. Anyone with the URL can post to the channel. Clear your clipboard history after use.

Ownership transfer grants control to another member. On the instance server this includes control of the instance. Deleting a server permanently removes its contents. The API protects the instance server from deletion. Finish pending sends, send or clear channel drafts and leave calls first. Check the server and member IDs, type the exact phrase shown and confirm separately. Both operations clear the local server transcript cache and reload the available channels. You may need to sign in again with MFA.

## History, synchronization and privacy

| Variable | Effect |
| --- | --- |
| `STELLARR_LANG` | Selects the sign-in language (`pl`, `en` or `de`). The first supported value in `STELLARR_LANG`, `LC_ALL`, `LC_MESSAGES` and `LANG` wins. |
| `STELLARR_URL` | Prefills the editable instance origin. |
| `STELLARR_SERVER_ID` | Selects the initial server ID. If unset, the API chooses the default server. |
| `STELLARR_FFMPEG` | Absolute path to a trusted FFmpeg executable for video. |
| `STELLARR_GST_LAUNCH` | Absolute path to a trusted Linux gst-launch-1.0 executable for portal capture. |
| `STELLARR_CAMERA` | A Linux video device path or Windows DirectShow camera name. |
| `STELLARR_CACHE_DIR` | Enables **plaintext** channel history on disk. Leave unset for memory only. |

The network worker keeps the current text channel and three recent channels in memory, up to 1,000 messages each. WebSocket events update the view. HTTP history and the change journal reconcile missed updates. Reconnecting refreshes viewer-specific metadata across loaded pages within a bounded request budget. A sync reset or a long gap can replace older pages with recent history. Counts, quotes and previews may lag after connection trouble.

Drafts stay in memory. Server switching waits for pending sends and requires you to send or clear drafts. Switching clears the previous server's transcript cache. **If disk caching is enabled, choose a dedicated private directory.** Files can contain author details, text, quotes, IDs, reactions, polls, link and attachment metadata and sync cursors. They exclude passwords, session cookies, drafts and private conversations. Restoration follows sign-in and an access check. Previously saved rows may be visible during synchronization.

Use the sign-out control beside your account and wait for confirmation. Sign-out and detected loss of access trigger channel-cache cleanup. Check for errors before leaving a shared device. Closing the window drops the in-memory session without requesting server logout. Cache files can survive closing the window. Downloaded files and clipboard contents remain outside cache cleanup.

## Checks and snapshots

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --release --locked -p stellarr-desktop -- --smoke-test
cargo run --release --locked --example chat -- target/chat.ppm
cargo run --release --locked --example chat -- target/older.ppm -240 420 580
```

The native smoke test presents eight scripted frames starting at sign-in and entering Demo and compares the rendered UI against the CPU reference. For headless use, the chat example writes a binary PPM. Its arguments are output path, signed scroll delta from the end, width and height. The default is 1280 × 800. Negative deltas reveal older messages.

To test against the repository API from `desktop/`, build the server and run the opt-in integration suite. Each test starts a fresh local Testing server with disposable accounts and temporary data. Install the `sqlite3` CLI to set a test MFA policy, seed a synthetic reset token and import a legacy PIN backup in disposable databases. No external mail is required. Encrypted DM and call compatibility tests use Node.js 24 or later on PATH to run the web client’s TypeScript code. The optional synthetic video test requires FFmpeg with libvpx and uses generated frames without opening a microphone, camera or desktop capture device. CI uses Node.js 26. The commands below use POSIX shell syntax. The SFrame test checks both directions against the web implementation for Opus, VP8 and VP9. DM integration tests cover the web safety code, encrypted messages, rotation, history, file transfer and migration of a web-generated PIN backup. They use synthetic identities and media. Email delivery, live desktop-to-browser calls and physical capture devices on Windows and Linux remain unverified.

```sh
cargo test --release --locked -p stellarr-client --lib web_sframe_interop -- --ignored
cargo test --locked -p stellarr-client --lib synthetic_video -- --ignored --nocapture
(cd ../api && cargo build --locked -p stellarr-api --bin stellarr-api)
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --release --locked -p stellarr-client --test real_api -- --ignored --nocapture
```

## Measuring performance

See [desktop chat performance](docs/engine-performance.md) for workload definitions, the offline GIF fixture and guidance on comparing batch percentiles.

```sh
cargo bench --locked --bench engine
STELLARR_JSON=1 cargo bench --locked --bench engine > target/bench.jsonl
cargo bench --locked --bench cache
cargo run --release --locked -p stellarr-desktop -- --benchmark
```

The second command uses POSIX shell syntax. Compare p50, p95 and p99 on the same machine and toolchain with other workloads idle. These harnesses exclude displayed FPS.

**Headless CPU** reports nanoseconds per operation, using nearest-rank percentiles of 201 batch averages after 20 warmup batches. Setup, correctness checks and image export are outside the timed sections.

- Timeline tests start halfway through 1,000 or 10,000 rows. They measure scroll with visible range lookup, height edits, and appending one message plus prepending 16 or 200. Insertions include allocation.
- Text wrapping consumes every line at 420 px. Scene preparation generates 1,000 or 10,000 messages in the initial channel, measures wrapped heights and indexes rows. A resize round trip changes the window from 1280 × 720 to 420 × 580 and back. The scene stores message bodies and heights, wrapping visible text again for drawing.
- Live cases use 1,000 synthetic client messages. They measure initial load, resize, unchanged snapshots and replacement of the final row. Separate variants include links, preview cards and pending GIF requests. They exclude networking, JSON decoding and GPU uploads.
- Idle tick samples a settled animation clock. Pointer crossing covers event dispatch between channel targets. Recording builds commands in a reused buffer with cached glyphs.
- CPU draw cases scroll up 17 px per sample. Full repaint draws the whole window, messages repaint fills the history viewport, and incremental scrolling moves pixels and repaints exposed strips. The harness compares pixels to full repaint after reversals, jumps, clamps and each timing run.

**Cache** reports nanoseconds per operation for 101 batches after five warmups. It covers JSON decoding, page and journal merges, lookup, duplicates, edits, snapshot creation and disk persistence. A cold miss uses an empty cache directory. Warm restoration reads previously saved data and may benefit from the OS page cache.

**Native GPU** reports wall times in microseconds for 120 frames after 10 warmups. Each frame scrolls 17 px. Scene recording includes input and animation. Submission includes uploads, instanced UI drawing and the final blit command. Through-submit time combines those stages. Queue wait measures the host blocking until completion and includes driver overhead. Acquisition and presentation are excluded. The benchmark synchronizes every frame, while interactive rendering requests redraws on demand.

## Source map

- [Layout](crates/ui/src/layout.rs), [input](crates/ui/src/input.rs), [animation](crates/ui/src/animation.rs) and [timeline](crates/ui/src/timeline.rs) handle hit testing, focus, transitions and visible rows.
- [Paint](crates/ui/src/paint.rs) implements clipping, compositing, masks, rounded rectangles and scrolling. The [recorder](crates/ui/src/paint/record.rs) shares geometry with the CPU renderer and caches glyphs in a 1024 × 1024 coverage texture. A separate 504 × 600 RGBA texture holds the mascot scenes and default avatars.
- [Language](crates/demo/src/language.rs) applies locale changes on the UI thread. The [worker message table](crates/demo/src/language/errors.rs) handles known static client errors and notices. Unmapped messages can still appear in Polish.
- Shared static labels use `web!("room.tabLinks")`. Run `node tools/bake-labels.mjs` from this directory after changing keys or catalogs and commit the generated Rust file. CI runs `node tools/bake-labels.mjs --check`. Rust builds and the native client use only the generated code. Use `tr!` and `tr_fmt!` for native wording and parameterized labels, keeping user input and identifiers in arguments.
- [Text](crates/ui/src/text.rs) uses embedded Outfit masks and [system font fallback](crates/ui/src/text/fallback.rs) for additional grapheme clusters. See the [character list](crates/ui/src/text/characters.txt) and [license](crates/ui/src/text/OFL.txt). Run `node tools/bake-font.mjs` to rebuild the masks from the web client’s Outfit files.
- [Icons and art](crates/ui/src/icons.rs) use the broken stroke variant from `packages/stellarr-icons`, the mark from `website/src/images/logo/small.svg`, and the login illustration, welcome sticker and 20 default avatars from `web/public/`. Run `node tools/bake-art.mjs` to rebuild them. Both generators work with Node 24+ and local Chrome. The compiled application embeds the generated files and needs neither tool at runtime. Friends empty states also embed WebP images from `web/public/mascot` at build time. Run `node tools/bake-emoji.mjs` to refresh the curated DM emoji and search terms from the web table.
- [Chat scene](crates/demo/src/lib.rs) and [view](crates/demo/src/view.rs) serve the [native shell](crates/app/src/main.rs), [image exporter](crates/demo/examples/chat.rs) and [engine benchmark](crates/demo/benches/engine.rs).
- [Sign-in form](crates/demo/src/login.rs), [live snapshots](crates/demo/src/live.rs) and [session controller](crates/app/src/session.rs) connect the native window to the [network worker](crates/client/src/worker.rs) and [channel cache](crates/cache/src/lib.rs).
- [Channel operations](crates/client/src/chat_ops.rs), [administration](crates/client/src/chat_ops/admin.rs), [moderation](crates/client/src/chat_ops/moderation.rs), [direct messages](crates/client/src/social.rs), [encrypted messages](crates/client/src/e2ee.rs) and [voice](crates/client/src/voice/mod.rs) use the signed-in session.
- [GPU presenter](crates/app/src/gpu.rs) and [shader](crates/app/src/ui.wgsl) draw the recorded commands.
- [Packaging](packaging/README.md) covers the Linux AppImage, Windows installer and CI checks.
