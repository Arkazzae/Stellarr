# Parity with the web client

The desktop client follows the web client's layout, sizes, words, keys and motion. This document goes area by area: where the code is on both sides, what the match covers where that is not obvious, and every known difference. Something the web client does and no list here names is meant to be the same. The [client guide](guide.md) describes the app itself.

Paths under **Web** are relative to [web/src/stellarr](../../web/src/stellarr/), and paths under **Desktop** without a link to [crates/demo/src](../crates/demo/src/).

To compare a screen, give both the same data and the same window size. The web side is a production build on a synthetic API, such as the [rail fixture](../../web/bench/rail/fixture.mjs), in a fresh Chrome profile. The desktop side is a connected scene on the same names and messages, drawn by a preview test or by a build with [`shots`](../DEVELOPMENT.md#checks-and-snapshots). What needs real hardware, a real identity provider or a screen reader is listed under [what to try on real hardware](../DEVELOPMENT.md#what-to-try-on-real-hardware).

## In every screen

Known differences:

- Native font weight, the shading of server tiles and the outline of a focused message box look slightly different.
- An overlay that lists choices is drawn by the app, where the browser shows its own control. The English date fields read dd/mm/yyyy and time fields `HH:MM`.
- In a window of 768 px or more used mainly with a finger, the buttons over an activity that failed to open and the rows of the question about what to share keep their mouse size.
- Tab and Shift+Tab move only between the text fields of one form. They do not walk the page, its buttons, dialogs or menus as on the web, and in code Tab always indents. A screen reader reaches every control with its own commands, and a row it goes to brings the next ones into view.
- Keys the web does not have: Ctrl+Shift+U opens the call and Ctrl+Shift+X stops the camera and the screen.
- A drag held still past the edge of a field goes on by whole letters and lines, and within a few pixels of the edge not at all. A browser scrolls by pixels.

## Start-up, loading and errors

**Web:** `pages/`, `components/shell/AppSkeleton.tsx`. **Desktop:** `outline.rs`, `error_notice.rs`, `login/instead.rs`, [session](../crates/app/src/session.rs).

A start with a kept session and a server switch show the web's outline of the app in the theme this device keeps, without the web's card of tips. A sign-in says **Sprawdzanie sesji…** on its own page until the app opens. A start that fails shows the web's card for no network and for a server that does not answer or answers with an error, with **Spróbuj ponownie**. A removed or banned account gets **Brak dostępu do serwera** with the reason and **Wyloguj się**. A server switch that fails keeps the old server and says so.

Known differences:

- **Zmień adres serwera** under the card is the app's own, as the app has no address bar.
- The app says when its server is older than it expects. The web client comes from its server and needs no such notice.
- When the app's connection stops on an error inside the app, **Połączenie przerwał błąd aplikacji** offers to connect again.

## Sign-in, registration, recovery

**Web:** `pages/`, `components/auth/`. **Desktop:** `login.rs`, `login/`, [kept session](../crates/client/src/kept.rs), [trust](../crates/client/src/trust.rs).

Known differences:

- The pages that ask for the instance's address and to trust a certificate have no web counterpart: a browser has an address bar and keeps certificates itself. See [servers the client accepts](../packaging/README.md#servers-the-client-accepts).
- An identity provider signs in through the system browser and the instance's approval page for the desktop, since the API has no return to a loopback address for native clients. Registration through a provider is finished in the browser, which asks for the invite link again.
- On Linux without a Secret Service, and on macOS when the app is refused its key in the keychain, neither the session nor the mark of a remembered device is kept after the app quits. macOS asks about that key again after each update.
- On macOS a passkey is on a USB security key only, to sign in with and to add. A browser there also has Touch ID, iCloud and a phone, which the system gives only to an app signed with an Apple certificate. A key with several accounts of one instance signs in to none of them by itself, where a browser lets you choose.
- A mark of a remembered device that the instance no longer takes stays sealed until a newer one replaces it, where a browser drops an expired cookie. The instance then does not offer **Kontynuuj na tym urządzeniu**.
- Nothing is copied or cut out of a password, a token, a PIN or a code, not even while the password is shown, where a browser copies both.
- In a low window the scene beside the form shrinks to fit, where the web cuts off its lower part.

## Server and channel rails

**Web:** `components/shell/rail/`. **Desktop:** `shell.rs`, `shell/servers.rs`, `shell/rows.rs`, `shell/navigation/`, `social/home/rail.rs`, [hub handling](../crates/client/src/worker/navigation.rs).

Unread counts follow the web's rules from the first screen: up to 50 of the newest messages in each text channel when the app connects, then what arrives. Channel and section orders the hub sends are applied without fetching history. A room that is taken away leaves in place, with its history and unsent message, while a call, every draft and open dialogs stay. [Drag and drop](../crates/demo/src/shell/navigation/drag.rs) of sections, channels and people works with the pointer and with the keyboard, and a screen reader hears each step.

Channels and sections that others make, rename, edit, move, hide or delete change in place, and so do the people in voice channels and the account's list of servers. An event about a channel the app has not heard of brings the channels anew, and what is written there counts as unread. A window that comes back to the front asks again when the last answer is 5 seconds old or more. A server of version 0.7.0 or older does not announce a new, renamed or deleted channel or section, nor a change of the list of servers other than a removal, so those show at the next such read.

After a reconnect or a change of access, an answer that is lost is [asked for again](../crates/client/src/worker/recheck.rs) after 1 to 30 seconds. Until it comes the client counts as disconnected, takes nothing from the hub, and rooms the change may have taken are off the screen.

Known differences:

- The web keeps showing those rooms until its next reconnect.
- The web's list of servers changes only when the page is loaded again.
- On macOS closing the window leaves the app in the Dock, signed in and in its call. A second start, a click in the Dock or on a notification brings the window back, and ⌘Q ends the app.
- The count that the installed web app shows on its icon is on the Windows taskbar button, on the app's icon in the Dock on macOS, and on Linux in docks that read the launcher entry signal.
- The open navigation and members drawers are solid over a wallpaper, and a closed one casts no shadow. On the web they are see-through, and the shadow stays at the window's edge.

## Room header

**Web:** `components/room/RoomHeader.tsx`. **Desktop:** `room_header.rs`.

No known differences.

## People and profile cards

**Web:** `components/roster/`, `containers/MiniProfileContainer.tsx`. **Desktop:** `roster.rs`, `roster/card.rs`, `roster/menu.rs`. See [profiles](profiles.md).

In your call the member menu adds the person's volume, **Bramka** and **Odszumianie**, with the web's defaults and storage per account. The [media guide](media.md#per-person-sound) says how their sound is processed. Cards of people, bots and webhooks are read to screen readers in full.

Known differences:

- The gate for another person opens on a fixed level instead of the web's learning detector.

## Messages

**Web:** `components/room/transcript/`. **Desktop:** `transcript.rs`, `transcript/`, `inline.rs`, `code.rs`, `reading.rs`, `outgoing.rs`.

Channels, threads and private conversations share one row painter, so formatting, code, links, cards, players, selection and the scrollbar are the same in all three. A channel opens at its newest message, **Nowe wiadomości** marks the first unread one, older pages load near the top without moving the view, and jumps glide on Chrome's curve for scripted scrolls. Words are measured in 1/64 px, as Chrome measures them. Arabic and Hebrew are shaped and reordered inside a left-to-right paragraph; see [bidirectional text](bidirectional-text.md).

Known differences:

- **Translation** runs the web's models in an engine of the app's own, so the same message comes out in the same words, but for a sentence of more than about 90: the app cuts it in two and translates both halves, where the web loses its end.
- With **Tłumacz automatycznie** on, the app translates by itself only what it takes for the other of the two languages. The web takes a message in a third one for that as well and puts nonsense in its place; the app leaves **Przetłumacz** under it.
- **Przetłumacz** does not stand under a message that is in the reader's language already, where on the web the button only goes away. A message with a block of code has one such line under it, not one for each part. A message that could not be translated automatically offers **Przetłumacz** again instead of an error.
- In a translation only the links and the mentions of the original can be pressed, and one that lost the marks of a spoiler is not shown.
- Translations stay in memory, up to 1,000 of channels and as many of the open conversation, and are made again after a restart. The web also stores them in the browser.
- A message on its way offers only **Kopiuj tekst** before the server has it, where the web's other actions ask the server for an ID it does not know. A channel sends one message at a time.
- A message inside a thread does not offer **Wątek**. The thread it opens on the web can never hold an answer.
- A selection keeps the blank lines of a copied code block, which the web loses. A drag that begins on a link selects its words, where Chrome drags the link. Files, cards and players inside a selection leave nothing in the copied text. Chinese and Japanese words are taken sign by sign. Shift with the arrow keys goes on past the place where the selection began, where Chrome stops. After Ctrl+A with a profile card open it goes on from the messages, without the card's words.
- Bold inside inline code is drawn in the regular weight, and a link under a spoiler gets no card.
- A typing sentence that does not fit ends in "…", where the web cuts it off.

## Sound, video and pictures in messages

**Web:** `components/room/attachments/`. **Desktop:** `chat_ops/clips.rs`, `images/gallery.rs`, [fetching](../crates/client/src/media.rs), [sound](../crates/client/src/voice/audio/player.rs), [video](../crates/client/src/voice/video/clip.rs). See [sound and video in messages](media.md#sound-and-video-in-messages).

Known differences:

- A Vimeo link opens in the browser instead of playing in its card: Vimeo sends its films in H.264, which the engine does not play.
- A YouTube video kept only in H.264, as some live streams are, shows YouTube's own message in its card.
- On Ubuntu 24.04 and later the AppImage opens YouTube videos in the browser, as the system refuses it the engine's sandbox; the deb plays them.
- A YouTube player takes a finger as a mouse. A tap clicks, but a push does not move along the film: over a card it scrolls the messages.
- Sound and a video over 64 MiB in an encrypted message, or over 512 MiB on an instance that takes such files, stay files to download. The web plays them at any size.
- A video is decoded by the processor alone, where a browser also uses the graphics card. Where that is too slow for a large file, half of its pictures are shown.
- A video of more than 8,847,360 px a picture, such as 8K, does not play.
- An HDR video looks paler than in Chrome, as its brightness is not fitted to the screen, and the wider colours of BT.2020 and PAL are shown as those of the screen.
- HEVC plays only where the system has an FFmpeg that reads it. The web leaves it to the browser, and some play it.
- While HE-AAC or AAC with more than two channels is still coming, a jump past what is here waits for everything before it, as in plain AAC of 24 kHz and less that does not say it is plain. The browser fetches from there.
- The viewer zooms, moves a zoomed picture and pauses a moving one. The web's does not.
- A decrypted picture offers no address to copy. The web's address opens nowhere else.
- At most twelve long GIFs and silent videos move at a time, and GIFs loop for ever.

## Message box and uploads

**Web:** `components/room/composer/`. **Desktop:** `composer.rs`, `composer/`, `editor.rs`, `suggestions.rs`, `chat_ops/attachments.rs`.

Files wait as chips over the field, upload as they are added, and can be reordered by dragging. A picture is sent with its size, a blurred stand-in and a copy of at most 1,280 px and 1 MiB. Drafts are [sealed on the device](direct-security.md#drafts-kept-on-this-device).

Known differences:

- The smaller copy of a drawing or a screenshot keeps every pixel where that takes less than the web's lossy WebP would. Where no FFmpeg can make the lossy one, a photo's copy is a JPEG and any other picture's a WebP without loss.
- As the box grows with a second line, the newest message stays at its edge. The web's slips under it.
- A file read back from a kept draft is uploaded again only after **Przygotuj plik**.
- A press on the send button, and in a thread one beside the message field, leaves the caret in the field.

## Search, pins, media and threads

**Web:** `components/room/panels/`, `containers/useThreadLayout.ts`. **Desktop:** `channel_panel.rs`, `channel_panel/`. See [threads](threads.md).

In a thread, the author, toolbar, links, spoilers, code, cards, players, files, polls, events and reactions of each message on screen are read to screen readers and take their focus. A thread or a channel panel that covers the room whole leaves the room out of what a screen reader reads; on the web it is still read.

Known differences:

- Deleted messages leave every tab at once. The web keeps the pages it has fetched until the tab, the search or the channel changes.
- A result whose message has a spoiler stays hidden, where the web shows its words.
- A video opened from the media tab plays in the player of its message. A browser starts a second one, so on the web the message's own player keeps its place.

## Inbox, events, polls and scheduled messages

**Web:** `containers/NotificationInboxContainer.tsx`, `containers/EventWindowHost.tsx`, `containers/ScheduledDialogContainer.tsx`. **Desktop:** `chat_ops/agenda.rs`, `chat_ops/agenda/`, `chat_ops/poll.rs`, `chat_ops/event.rs`. See [live updates and scheduled messages](live-agenda.md).

Known differences:

- An inbox row about an event can be opened with the keyboard, and it opens the event's card from the Friends page and from another server too. The web does neither.
- The emoji panel of a poll is the message box's, 392 px wide where the web's here is 352.

## Friends and private messages

**Web:** `containers/FriendsRoomContainer.tsx`, `containers/DmChatContainer.tsx`. **Desktop:** `social.rs`, `social/`, [client](../crates/client/src/social.rs).

As on the web, private messages have no reactions, replies, edits or link cards.

Known differences:

- The web draws a hover toolbar over private messages whose buttons do nothing, and lists the same actions under the dots on a phone. The app leaves the toolbar out, and its dots offer saving a file and copying.
- **Kopiuj identyfikator** is in the message menu with **Tryb dewelopera** on, where the web leaves it out.
- The device remembers which conversations were encrypted on it, and none of them takes plain text until its switch-off is accepted here once, also after a restart.
- While your own call is still plain, the lock beside the name stays away, where the web's follows the conversation's switch.
- One encrypted conversation is open for sending at a time, so unlocking another leaves a call in the first on the key it has.
- Changing how the account's keys are kept asks you to end a call first.

## Encryption

**Web:** `containers/EncryptionDialogsContainer.tsx`, `components/account/panes/EncryptionPane.tsx`. **Desktop:** `social.rs`, `appearance/encryption.rs`, [client](../crates/client/src/e2ee.rs). See [encrypted direct messages](direct-security.md).

Known differences:

- The account's key stays on the device between runs in a file sealed under a key that the system's key store holds, where a browser keeps it in its own storage. Without a key store it stays in memory until sign-out or quitting.
- A record of confirmed codes that does not read is never written over: every contact counts as reported different until a code is confirmed, every conversation asks before plaintext, and a consent given meanwhile holds only until the app quits.
- A new recovery code is never shown on a shared screen: the settings hold it back, as they do new backup codes and an authenticator's QR code and key, which can still be copied. A password or a backup code typed there to confirm a change is dots meanwhile, whatever its button says. The messages side stops the share before it shows a recovery code or a safety code.

## Voice, video and sharing

**Web:** `containers/CallStage.tsx`, `components/voice/`. **Desktop:** `shell/media.rs`, `shell/media/`, [client](../crates/client/src/voice/mod.rs). See [voice and video](media.md).

The call has the room's place beside the rail and the members. The dock, the call bar, its menus, the soundboard's panel and the stage have the web's measures at each of its widths. Cameras go out as VP8 and screens as VP9, or VP8 in encrypted calls, in the web's two layers, with libvpx set as Chrome sets it. The client measures its uplink while a camera or screen is on, keeps the voice's room, and makes the picture smaller or turns the larger layer off when there is too little. The voice goes at the web's rates and in an encrypted call at a constant bitrate without pauses. A lost media session and a lost connection to the server are waited out with the web's times.

Known differences:

- While the call's room is out of view the dock also shows what its line does not say: a private call that failed, a seat the server ended, somebody's sound that does not arrive, and a microphone, camera or screen that failed in a call that goes on. The web says these in the call's room alone. The dock's notices have no cross either: one that lasts stays until it is over, and one of something that has happened goes after 12 seconds. Copied diagnostics have fewer fields.
- The web's sentence for a connection to the media server that carries no sound at all is not shown.
- While the microphone is open and quiet, the app sends a frame of silence every 400 ms, as the web does not tell a quiet seat from one whose sound is lost.
- Nothing is sent to a private call without the other person in it, where the web sends to a media server that passes it to nobody.
- Muting closes the microphone, where the web keeps it open and silent. A call muted while it connects does not open it.
- When the call moves to the system's microphone, its notice says so, where the web changes it without a word. Without a microphone both clients keep the call and try again when a device is plugged in. The app also tries by itself every few seconds, and so finds one that another program let go.
- A microphone chosen during a call that does not open leaves the one in use as the choice, where the web leaves the failed one chosen. On Linux without a sound server, two names of one card cannot be open together: the microphone in use then closes for the other, and the call hears nothing of you for that moment.
- A device that has not opened after 5 seconds counts as one that does not open, where the web goes on waiting for the browser's answer. Both begin the call without the microphone after 3 seconds.
- A camera that is already on is never opened a second time. Choosing it by its name, or the system's when that is the one in use, changes nothing in the picture. A preset that asks for more than the camera gives just then closes and opens it, so the picture stops until the camera shows something again; a lower one takes the same pictures and only sends them smaller.
- On Linux a laptop's camera behind Intel's image unit is listed only where the system offers it as a video device of its own. A browser may also reach it through PipeWire.
- After a moderator moves the call into a channel this device has not heard of yet, the dock stays without a name, so that you can hang up. The web hides it until the channel is known.
- The share of a screen starts from a question with the source and the sound, where the browser shows its own.
- The talk key, and with a second switch the two mutes, can [work while another program is in front](media.md#shortcuts-in-other-programs), which a browser lets no page do. The box **Poza oknem Stellarr** for them is the app's own.
- **Obraz w obrazie** is a window of the app's own, without playback controls. On Wayland it neither stays on top nor opens in the corner, and since a window there cannot place itself, a finger only pulls its right and bottom edges. Only on Windows does it open without taking the focus.
- **Otwórz w osobnym oknie** moves the stage into a second window of the same app, where the web opens a second client that takes the call over. The button hides while you are in an activity of the call. On Wayland the app cannot bring that window to the front, only ask for attention.
- A VP9 stream that changes size between key frames is scaled until the next one.
- A screen shared through the Linux portal keeps the size it started with as its largest until the share starts again.
- The soundboard's arrow keys move between its pads, and its volume moves by 5 % a key.

## Noise reduction

**Web:** `lib/voice/capture/`, `components/voice/MicMenu.tsx`. **Desktop:** `shell/media/menus.rs`, `appearance/voice.rs`, [capture](../crates/client/src/voice/audio/processing.rs), [suppressors](../crates/denoise/src/lib.rs).

Speex, RNNoise and GTCRN are compiled in from the web's pins. Speex and RNNoise match the web's records sample for sample, and GTCRN's gains lie within 0.25 dB for each 10 ms block. The speech detector, its gate and automatic gain are the web's [detector](../crates/denoise/src/detector.rs) and are held to its capture records, with gains within 0.1 dB and peaks within 0.05 dB.

Known differences:

- There is no download and no download ring.
- **Przeglądarki** runs WebRTC's suppressor from the Sonora library, at the level Chrome uses in a call.
- Your own speaking ring follows the web's detector. Other people's follow the level of their decoded sound.

## User settings

**Web:** `containers/UserSettingsContainer.tsx`, `components/account/`. **Desktop:** `settings_frame.rs`, `appearance.rs`, `appearance/`, `settings_security/`. See [custom palettes](custom-themes.md) and [notifications](notifications.md).

Known differences:

- Linking a provider, and confirming a change on an account without a password, go through the system browser: the app signs in again at the provider and goes on with the session it is given, where the web uses a ticket bound to its own session. A browser already signed in to the instance skips the page that links, and the app says that nothing was linked. An account without a password cannot link another provider this way.
- The interface draws 17 of a theme's 18 colours. The last, `backgrounds.dark`, shows only in the palette and the file.
- **Motyw z BetterDiscord** asks the theme's site directly, over HTTPS and public addresses only, where the web reads it through the server. That site sees the person's address, and a system proxy is not used.
- A wallpaper is hidden while the screen is shared.
- The app does not enrol in Web Push, so nothing arrives once it is closed. While it runs, it shows system notices itself.
- The language pane says in words of its own where messages are translated and what is stored, as the web's speak of the browser. Where the server does not have the model of this version of the app, it says so under **Ta para języków jest niedostępna.**
- **Zaawansowane** also says the app's version and where its log is.
- The up and down arrows go from control to control, where a browser scrolls the pane.

## Server settings and moderation

**Web:** `containers/ServerSettingsDialog.tsx`, `components/settings/server/`. **Desktop:** `chat_ops/sheet.rs`, `chat_ops/sheet/`, `chat_ops/moderation.rs`.

Known differences:

- A new webhook's address is masked. The web shows it whole in a field.
- A list that does not load says so and offers to read it again. The web does so for webhooks and bots only and shows the others as empty.
- During a call a played sound goes through the call's output, where the web plays it in the page.
- A sound can be dropped into the first and the last place.
- In narrow panes the overview's card stands over its words, and a role's colours under their name.

## Creating servers and the import

**Web:** `components/settings/server/ServerCreateModal.tsx`, `components/settings/server/ServerDiscoverModal.tsx`, `components/settings/server/DiscordImportModal.tsx`. **Desktop:** `chat_ops/servers.rs`, `chat_ops/servers/import.rs`, `chat_ops/sheet/making.rs`. See [import from Discord](discord-import.md).

Known differences:

- An invite link to another Stellarr instance opens the app's address page with that address, because the app connects to one instance at a time. The web opens it in a new tab. Before that the app asks the address whether it is an instance; any other site opens in the browser.

## Channel and section settings

**Web:** `components/settings/channel/`. **Desktop:** `chat_ops/sheet/scope.rs`, `chat_ops/sheet/exceptions.rs`, `chat_ops/sheet/making.rs`.

Known differences:

- The owner's role is not among the roles with exceptions, because the server keeps none for it.

## Activities

**Web:** `containers/ActivityHost.tsx`, `containers/ActivityWindow.tsx`, `components/voice/`. **Desktop:** `chat_ops/activities.rs`, `chat_ops/activities/`, `shell/media/activity_slot.rs`. See [activities](activities.md).

HTML and JavaScript activities run in the Chromium-based engine that every package carries, on Windows, macOS and Linux, under the web frame's `sandbox` and `allow`, painted at the display's pixels, up to 2048 a side and 2048 × 1536 in all, which two pages share. Your own activity and the call's run side by side, each page in a helper process of its own.

An activity that declares `input.keyboardLock` has every key in full screen, Esc included; holding Esc for a second and a half leaves, and the app's own line says so where a browser shows its bubble.

Known differences:

- Quizzes run in the app itself, without the engine.
- Loading, a failure and reconnecting are drawn by the app over the content, with a limit of 20 s. The web shows the frame as the page draws it.
- The app shows people's cameras over the page in VP8 and VP9 only.
- If a call falls back to the system's microphone, the level a page reads goes on, where the web ends it. Outside a call it is the microphone chosen in the app, where the web takes the browser's default.
- On a server that gives activities addresses of their own (`STELLARR_ACTIVITY_DOMAIN`), what an activity writes to its browser storage is gone when it closes. On the web it stays in the browser. What it saves through Stellarr stays in both.
- Such an activity starts no service worker, cannot lead its frame to another address, and needs a certificate that browsers accept for its address, also when you accepted the server's own by hand.
- The preview for authors of activities runs in the web's development server, not in the app.
- Pages do not play H.264 or AAC.
- On Linux a page gets WebGPU only where the app itself draws with Vulkan on a graphics card.
- `session.shell.keyboard.hold()` changes nothing in the app, which has no browser shortcuts.
- In a page a list stops when the finger lifts; a browser lets it run on.
- A finger held on a page's text selects the word, without the browser's handles to move the ends.
- A page hears that you paste, not the key pressed for it. On Linux it gets the clipboard's text alone, not its picture, files or formatting.
- Words a page copies lose their formatting, and on Linux nothing but words reaches the system's clipboard.

## Text

**Web:** `styles/themes/font-faces.css` and each element's CSS type. **Desktop:** [text](../crates/ui/src/text.rs), [generated files](../DEVELOPMENT.md#generated-files).

At 100 % the letters are cut from Chrome's page text at the web's sizes and weights, and pairs kern by Chrome's own measurements. Above 100 % Outfit is drawn at the display's size with the same widths. Lines end where Chrome ends them, inside a word after a hyphen or a dash too, and the headings and notes that the web sets with `text-wrap` are evened out by Chrome's rule.

Known differences:

- The 29 letters Outfit lacks and other scripts come from the system's fonts, and so can look different on each system. On a system with no fonts at all the app still draws Outfit.
- A soft hyphen lets a line end but is not drawn there. The web shows it as a hyphen.
- A line that is within a few 64ths of a pixel of its room may end a word earlier or later than on the web, as each letter's width is rounded to 1/64 px.
- At 125 % and above some text sits 1, seldom 2 or 3, device pixels above or below the web's.
- On macOS code is drawn in Menlo unless SF Mono is installed as a font.

## Motion

**Web:** each component's transitions and keyframes. **Desktop:** [motion](../crates/ui/src/motion.rs), `dialog.rs`, [the system's setting](../crates/app/src/calm.rs).

**Ogranicz animacje** lands everything at once. The system's wish for less motion changes what the web's `prefers-reduced-motion` rules change. It is read on Windows, on macOS and through the Linux desktop portal, and followed while the app runs.

Known differences:

- What lies behind a dialog is darkened and blurred, as the web's styles ask for. The web's build loses the blur in Chrome. Where the graphics driver refuses it, the app only darkens.
- Jumps to a message, to the newest one and to a group of emoji land at once with **Ogranicz animacje**. The web still glides there.

## Window and display

**Web:** the browser. **Desktop:** [window loop](../crates/app/src/main.rs), [GPU presenter](../crates/app/src/gpu.rs), [window place](../crates/app/src/place.rs), [zoom](../crates/app/src/zoom.rs), [touch](../crates/app/src/touch.rs).

The window opens at the size and place it was left in. F11 fills the screen, and Ctrl with +, − or 0 or the wheel zooms in Chrome's steps, without showing the percentage. A lost GPU, after a driver update or an unplugged external one, gets a new device and the windows carry on. Covered and minimized windows draw nothing. Wheel notches and keys ease over Chromium's curve, and a finger taps, swipes with Chrome's fling and holds for the context menu, to lift a row or to select words in a field.

Known differences:

- Above 100 % a whole list of messages may stand 1 device pixel higher or lower than the web's, as some conversations do, and up to 3 in a window as narrow as a phone.
- At 125 to 175 % long settings panes and the dialog for a new event end 1 to 5 device pixels low. The lower edges of cards and groups are up to 1 off, dashed lines have dashes of another length, and the arrows of folded categories are sharper than the web's.
- With Windows set to scroll one screen at a time, a notch goes by a page in the messages, the columns beside them, the settings and a call's tiles. Smaller lists, such as the emoji and the room's dialogs, go by three lines.
- A finger held on the words of a profile card selects nothing, where a browser selects the word.
- Under 320 × 300 px the view's top left part shows, and a window past the GPU's largest texture shows the part that fits.

## Files, running copies and errors

**Web:** the browser. **Desktop:** [downloads](../crates/downloads/src/lib.rs), [one copy](../crates/app/src/instance.rs), [fatal errors](../crates/app/src/fatal.rs), [log](../crates/app/src/journal.rs).

Saved files go to the system's downloads folder, three at a time, with the progress on their button, which cancels a file on its way when pressed again. One copy of the app runs for each person: a second start brings the open window forward, or on Wayland asks for attention, and exits. When the app has to stop, it writes why to the log and shows a dialog that names the log.

Known differences:

- On Linux the dialog about a stop comes from zenity or KDialog. Without both the app draws a plain window of its own, which a screen reader does not read. A Wayland session with no X server gets no dialog then, only the log and the standard error.

## Install and updates

**Web:** the browser. **Desktop:** [packaging](../packaging/README.md).

Linux x64 gets an AppImage, a deb, an rpm and a package for Arch Linux, Windows x64 an installer for one user and a portable ZIP, and Macs with Apple silicon a disk image. The app looks for its new versions on GitHub, brings them itself and [takes them with a restart](guide.md#new-versions), where the web client is new with the next load; **Zaawansowane** has the switch for it. It can start with the system on all three, on macOS once it is in **Applications**.

Known differences:

- macOS lets the app open for the first time only after **Open Anyway** in its settings. After every new version it asks again for the login password and for the microphone, the camera and the screen, which a browser is asked once.
