# Client guide

This guide goes through the app screen by screen. It uses the Polish button names. The interface is also in English and German: use the language button at the foot of the sign-in window, or **Język** in the user settings. Server and channel names, messages and what people type keep their own wording.

## Before the app opens

The account screens follow the web client: one column with the Stellarr mark, a heading and the form, and the page's mascot scene beside it in windows at least 960 px wide. Narrower windows show the page's sticker above the heading, and a page that reports a problem shows its sticker at every width. A page taller than the window scrolls with the wheel or by the thin bar at its edge. The screens wear the theme this device last showed, or the system's scheme when that theme follows it.

The language button and the instance's address with **Zmień** stand at the foot of most of these pages, since the app has no address bar. The app starts in the language last picked on this device. Without a pick it starts in the system's display language if that is Polish, English or German, else in English. A language chosen under **Język** in the settings is saved to your account at once.

### Choose the instance

Start on **Połącz z serwerem**. Enter an instance origin such as `https://chat.example.org` without a path and choose **Dalej**. A bare host name gets `https://`. The app accepts HTTP only for loopback development.

The app asks the instance what it offers first. An empty instance opens the owner setup and a known one opens sign-in with its name. An address that does not answer shows **Serwer nie odpowiada** with **Spróbuj ponownie**; **Zmień** at the foot goes back to the address. A server whose certificate this computer does not trust shows **Połączenie nie jest prywatne** with the certificate's SHA-256 fingerprint; see [servers the client accepts](../packaging/README.md#servers-the-client-accepts).

On a server older than the app expects, sign-in says so and a card over the messages, **Ten serwer ma starszą wersję Stellarr**, names both versions; **Zamknij** puts it away until the app or the server changes, and whoever runs the server can update it.

With `STELLARR_URL` set, or else at the instance you last signed in to, the app opens sign-in for that address and shows **Sprawdzanie sesji…** until it answers. With a session kept on this device the app's outline shows instead until the app opens. If the app cannot open, a card says why and offers **Spróbuj ponownie**, with **Zmień adres serwera** under it. An account removed or banned from the server sees **Brak dostępu do serwera** with the reason and **Wyloguj się**.

You can sign in to a server with no readable text channel. The card in the room then offers **Znajomi** and, if you can manage something on the server, **Serwer** for its settings.

### Sign in

- **Zaloguj się** submits your login or email and password. **Pokaż** reveals the password until the window loses focus.
- **Nie wylogowuj mnie na tym urządzeniu** under the password is checked at first. It keeps the session on this device, so the next start is signed in, and asks the server for its long session. Unchecked, nothing is kept and the next start asks again. An account made here is kept the same way. Signing out or the server ending the session deletes it. See [sessions kept on this device](direct-security.md#sessions-kept-on-this-device).
- **Klucz dostępu** starts passwordless sign-in on instances that offer it. Windows shows its own passkey prompt. Linux needs libfido2 1.10 or later and a single attached FIDO2 security key. On a Mac it means a FIDO2 security key in a USB port, not Touch ID or iCloud. Check the full instance address before you use a key. See the [passkey guide](passkeys.md).
- Each sign-in provider of the instance has its own button under its name, in the instance's order. It opens the provider's sign-in in the default browser, which then shows the instance's **Zatwierdź logowanie** page. Approve only a request you just started. The app then signs in on a session of its own; the browser never sees it, and the app never sees the browser's. **Anuluj** stops waiting, and a request runs out after two minutes.

### The second step

If the server asks for a second step, the page names the account it is for. **To nie ja** or Escape returns to sign-in.

- An account with a passkey starts on it, where this system can ask for one. Otherwise enter the six digits from your authenticator app; they are checked as soon as the last one is typed. With several apps, choose one under **Aplikacja** first.
- For an email code choose **Wyślij kod**. The button counts down until another can be sent.
- **Inne sposoby potwierdzenia** lists the other methods and **Kod zapasowy**.
- **Nie pytaj o kod na tym urządzeniu przez 14 dni**, with the number of days the server sets, asks the server to remember this device. On a device it remembers, the step starts with **Kontynuuj na tym urządzeniu**, which answers it without a code. Signing out keeps the device remembered.

If the server requires a second step and you have none, its page opens on **Aplikacja uwierzytelniająca**. Scan the QR code with your authenticator, or type the key shown in groups of four, or copy it with **Kopiuj**. Then enter the code it shows and choose **Włącz**. The QR code is drawn on this device. **Inne sposoby** offers **Klucz dostępu** and, where the server can send mail, **Kod mailem**.

Then save the single-use recovery codes, for example with **Kopiuj wszystkie** or **Pobierz plik**, which asks where to save `stellarr-recovery-codes-<username>.txt` and makes it readable only by you on Linux and macOS. Tick **Kody są zapisane w bezpiecznym miejscu** and choose **Przejdź do Stellarr**.

### Join with an invite

**Mam link zaproszenia** opens a field for the invite link or the code at its end. **Dalej** shows where the invite leads: the server, who invited you, its channel and how long the link works, or **To zaproszenie nie działa**.

**Załóż konto i dołącz** opens registration: display name, username, email and password. The username follows the display name until you type your own. The bars under the password show its strength. **Zaloguj się** there, or **Mam już konto, zaloguj mnie** on the invite's page, opens sign-in, which then joins the invite's server; a provider sign-in does too.

Under the form, each provider that may create accounts has a button to make the account without a password. It opens the registration in the browser. There choose **Mam link zaproszenia** and paste the link, then sign in here with the same provider.

### Set up a new instance

An empty instance opens the owner setup in three steps.

1. Enter the **Kod konfiguracji** from the server log and the account details, then choose **Dalej: pierwszy serwer**.
2. Name the server, optionally describe it, name the first text channel and choose whether to add a voice channel, then choose **Utwórz konto i serwer**. A refused setup code or account detail returns to the first step.
3. The app makes the first invite link and shows it to copy with **Kopiuj**. A loopback instance shows only the code, because a link with that address would open on the other person's own device, and **Skonfiguruj dostęp dla znajomych** opens the guide to a public address. **Przejdź do serwera** opens the app.

### Lost password or second step

- **Nie pamiętam hasła** requests a password reset email. Delivery depends on the server's configuration. **Wyślij ponownie** sends it again after 60 seconds and **Wpisz inny adres** goes back. The link opens in the browser. To finish here instead, choose **Wklej link z wiadomości**, paste the same-instance link or the code at its end, enter a new password and choose **Ustaw nowe hasło**. Sign in again after resetting.
- If an administrator reset your account's security, sign-in asks for the **Kod odzyskiwania** they gave you. It stays readable as you type. After it, set up a second step as above, under the heading **Ustaw nowe zabezpieczenie**.

## The window, the keyboard and touch

- The window opens at the size and place it was left in, on the screens there are at that moment. F11 fills the screen. Ctrl with **+**, **-** or **0**, or with the wheel, zooms as a browser does. On macOS use Command for these keys and the other Ctrl shortcuts; the wheel, Ctrl+Shift+X and Ctrl+Shift+U keep Ctrl.
- Tab and Shift+Tab move between the text fields of a form, such as the sign-in page or a dialog, and Enter sends it where the form has one answer. They do not move through buttons, lists or the page. In a list of suggestions Tab takes the one that is lit, in code it indents, and an activity that has the keyboard gets it as any other key. The arrows and Enter work in menus and lists, and Escape closes menus and dialogs. A [screen reader](accessibility.md) reaches every control with its own commands.
- Below 768 px the server rail and the channel list move into a drawer behind the menu button, and context menus open as sheets at the foot of the window.
- A finger taps, swipes and flings lists. Held still, it opens the menu a right click opens, or lifts a row that can be moved. Held on a word in a text field, it selects the word, takes the ones beside it as it moves, and opens the field's menu once you lift it. Where a finger is the computer's main pointer, controls take larger touch sizes.
- The right button or the menu key on a text field offers cut, copy, paste and select all. A password, PIN or recovery code can only be pasted and selected.
- **Ogranicz animacje** under **Wygląd** stops animations. The system's own setting for less motion stops most of them.
- One copy runs per person. Starting the app again brings the open window forward, or on Wayland asks for attention.
- The app's icon counts unread private messages and mentions: on the Windows taskbar button, on the app's icon in the Dock on macOS, and on Linux in docks that read the launcher entry signal, such as KDE Plasma, Ubuntu's dock and Dash to Dock.
- On macOS the menu bar has the usual entries for the app, editing, zoom, full screen and the window, with their Command keys.
- On macOS the red button and ⌘W close the window and leave the app in the Dock: you stay signed in, notifications and the count keep coming, and a call goes on. A click on the app in the Dock or on a notification brings the window back as it was, and so does **Główne okno** in the **Okno** menu. ⌘Q ends the app. On Windows and Linux closing the window ends it.
- The window's title bar is light or dark with the app's theme. On Linux that depends on the desktop, which may draw the bar its own way.

## Use text channels

### Find your way

- **Servers.** The column at the left holds your servers. Its top tile opens friends and direct messages and shows the unread count of your conversations. The tile at its foot opens on hover or focus to create a server, browse public servers or open activities for yourself; it closes when the pointer leaves it, on a second click or with Escape. Rest the pointer on a tile to see its name.
- **Channels.** Select a server and a channel. Click a section heading to fold it. Threads stand under the channels that have them. In every voice room the rail shows who is on camera or sharing their screen, and in the room you joined also who is speaking.
- **Unread.** Unread channels show a heavier name and a count from the first screen. The app counts up to 50 of the newest messages in each text channel when it connects, then adds what arrives, including what came during a lost connection. Your own messages and system lines do not count, a reply in a thread counts on its channel, and a muted channel still shows its count. Badges show 99+ above 99 and give way to the row's buttons under the pointer.
- **Read markers.** A channel opens at its newest message, and **Nowe wiadomości** marks the first block posted by someone else since you last left it. Leaving a channel or switching to another server marks it read at once; signing out or closing the app does not. A channel you read on another device clears here too.
- **Channel menu.** Right-click a channel or voice room, or press the menu key or Shift+F10 on it, for the actions your permissions allow: mark read, mute or restore its notifications, invite people, move it to another section, open its settings, delete it or, in developer mode, copy its ID. A bell marks channels whose notifications you muted.
- **Manage the rail.** Channel managers get a cog on the row under the pointer that opens **Ustawienia kanału**, a gear on each section heading for **Ustawienia sekcji**, and a **+** that opens **Nowy kanał**. Drag channels, sections and people in voice rooms to move them. With the keyboard, Space lifts the focused row, the arrows move it, Space drops it and Escape puts it back.
- **Invite people.** Members who can manage the server get an invite button in the rail header and an invite item in the channel menu. Both open **Zaproś znajomych**: search your friends and choose **Zaproś** to send one the server's link, or copy the link for anyone else. A server without one offers **Nowy link**, and a loopback instance shows only the code.
- **People.** From 1024 px up the list of people stands beside the room, as faces or with names, and the app remembers which. In narrower windows the members button opens it as a drawer. Select a face to open a profile. Right-click a row, a message's author or a person in a voice room to open the [member menu](profiles.md#member-menu); the menu key or Shift+F10 opens it on a focused row.
- **Your account.** Press your name at the foot of either rail, or type `/status`, to open the panel over your account row. **Twój status** takes an emoji and a line of text, up to 128 characters as the server counts them. Enter or the tick saves it and the cross clears it. Below it choose **Online**, **Zaraz wracam**, **Nie przeszkadzać** or **Niewidoczny**; the choice stays when you switch servers or reconnect. **Wyloguj się** is at the bottom.

### Read

- Scroll with the wheel, a touchpad, a finger, Page Up and Page Down, or drag the bar at the right edge. On Windows a notch of the wheel goes as far as the system's mouse settings say, one screen at a time included. Older pages load as you approach the top, and **Wczytaj starsze wiadomości** over the first message requests one directly. The words on screen stay put as messages arrive or older pages load.
- Away from the end, a round arrow at the bottom returns to the newest message. It changes to **Nowe wiadomości** once something arrives below.
- A search result, a pinned message or the line above a reply moves the list to that message and highlights it briefly. Up to five older pages load first if needed.
- A link opens in the browser at once. Only a link whose words are a different address asks first, before that address is contacted, and then opens in the browser. An invite link to this instance opens its join card in the app. One to another Stellarr instance opens the address page with that address filled in: **Dalej** disconnects from this instance and shows where the invite leads, and **Wróć do …** goes back. A call goes on until then, and the page says so: where it is, whether your microphone is on, muted or in push to talk, and whether your camera or your screen is seen. Its buttons mute you and end what the others see. The keys for muting, for the sound and for talking work there as in the app, and in a field a single key types. If the connection here ends meanwhile, the page says so and stays. You stay signed in here if this device keeps the session.
- A text over eight lines folds under **Zobacz więcej**. A click uncovers a spoiler.
- A message of one to three emoji alone is drawn large. A bot's reply names who used which command. Notices from the server itself carry the server's name and picture.
- System fonts supplement the bundled Outfit letters, so emoji and other scripts depend on the fonts of this computer. Arabic and Hebrew are shaped and reordered; see [bidirectional text](bidirectional-text.md).

**Code.** A block of code shows its language, its number of lines and a button that copies it. Choose the language's name to colour the block as another one, for yourself only. More than sixteen lines start folded; **Pokaż całość** opens them. Long lines do not wrap: scroll them with Shift and the wheel, a touchpad, a finger, or the scrollbar.

**Select and copy.** Drag over the text of messages, in a channel, a thread or a private conversation, to select it by letter, also across several messages. A double click takes a word, a triple click the whole line, and Shift+click extends what is selected. So do Shift with the arrow keys, Home, End, Page Up and Page Down; with Ctrl the arrows, Home and End go by words and paragraphs and to the first and the last message, on macOS with Option and Command. Hold the pointer beyond the edge of the list to scroll on. Ctrl+C copies it as plain text, with server emoji by their names; the words under a covered spoiler are left out. In a channel or a private conversation, Ctrl+A outside a field selects every loaded message, and the words of an open profile card with them. **Kopiuj tekst** in the message menu copies the whole message. The status and the "about me" on a profile card are selected and copied the same way.

**Translate.** Once translation is turned on under **Język** in the user settings, **Przetłumacz** stands under messages that are not in your language. It puts the translation in place of the words, and **Pokaż oryginał** brings them back. **Tłumacz automatycznie** does the same by itself for the messages on screen, in channels, threads and private conversations. The models know only Polish and English, so a message in another language waits for **Przetłumacz**, and what comes of it makes little sense. **Kopiuj tekst**, a reply's quote and editing take the author's words; a selection is copied as it stands on screen. Messages are translated on this computer, see [what stays on this device](#what-stays-on-this-device).

### The channel panel

The panel button beside the bell opens the channel panel with **Szukaj**, **Przypięte**, **Multimedia** and **Linki**. It reopens the last tab and keeps the query. At 1280 px and wider it docks beside the conversation; narrower windows show it as a drawer over the room.

- **Szukaj** covers messages, file names and links in this channel. It starts after two characters and a short pause, or at once with Enter. **Pokaż starsze wyniki** loads older results.
- **Multimedia** shows pictures in the gallery. Recordings play right in the list. Press a video to watch it on a page of its own; a right click there copies its address, saves it or opens it in the browser. A video too large to play here, or in a format the app does not read, is saved instead.
- Left and Right switch tabs, Up and Down move through results and Escape closes the panel. It also closes if you lose access to the channel.

Ctrl+F searches only the loaded messages.

### Write

- Enter sends and Shift+Enter adds a line. Up in an empty field edits your latest message. The field grows to eight lines, or fewer when a third of the window is shorter. Escape closes the formatting bar, the search or an edit and keeps the draft and the reply.
- Your message stands at the end of the list as soon as you send it. If the send fails it goes from the list, and its words, files and reply stay in the field to be sent again.
- Every channel, thread and conversation keeps its own draft with its files, over a server switch too. With **Nie wylogowuj mnie na tym urządzeniu** and a system key store, drafts also survive a restart, sealed on this device. A file that comes back waits for **Przygotuj plik** before it goes up. Signing out deletes the drafts. See [drafts kept on this device](direct-security.md#drafts-kept-on-this-device).
- The formatting button opens a bar above the field with bold, italic, strikethrough, spoiler and inline code. The shortcuts are Ctrl+B, Ctrl+I, Ctrl+Shift+S for strikethrough and Ctrl+E for inline code.
- In code mode Enter adds a line, Ctrl+Enter sends, Tab indents and Shift+Tab outdents. The app recognizes the language, or you pick one. A text longer than 20,000 characters goes as code, up to 100,000.
- Windows narrower than 768 px and touch input keep emoji and the microphone beside the field, and the microphone gives way to send while you type. Formatting, code and GIF are then in the sheet behind **+**.

**Commands.** Type `/` in the field or choose **+** for the commands that work there: **Plik**, **Ankieta**, **Wydarzenie**, **GIF**, **Wiadomość głosowa**, **Zaplanuj**, **Kod**, **Spoiler**, **Przypięte**, **Status**, **Wyrzuć**, **Zbanuj** and those of the server's bots. Words after a command fill its fields, as in `/ankieta Kiedy gramy?`.

**Attach.** Choose **+ → Plik**, drop files on the window or paste them, a copied picture included, into the field. Each file waits as a chip over the field: × removes it and stops its upload, a failed one can be tried again, and dragging a chip changes the order the files go in. Send waits until every file is on the server, then posts them with the words, or alone. A field holds up to ten files, each up to 64 MiB. The server validates media types and can enforce a lower limit. With a thread open, the thread's field takes the files. A picture goes up with its size, a blurred stand-in and a smaller copy, so it keeps its place in the message while it loads for others.

**Record.** The microphone in an empty field starts a voice message at once, and so does **/głosówka**. It can last ten minutes, and you can listen to it before you send it. It goes alone, without words or files. Escape or the × drops it.

**GIFs.** Choose **GIF** next to emoji, type `/gif`, or open the sheet behind **+** in a narrow window or with touch input. Selecting a tile sends the link at once and keeps your draft. See [channel GIFs](gifs.md) for provider requests, privacy and preview limits.

**Bots.** Pick the bot's command, fill in its fields in the message box and press Enter. A field that takes true or false offers both words in a list once you press it, type in it or press the down arrow. The bot's name beside the command, in the list and over the fields, opens the bot's card. The command stays in the field until the server has taken it, and a refusal is said under the box. Then a line under the last message, which only you see, says that the bot is working on it, and the bot's answer replaces that line. If the bot declines, the line gives its reason. If it does not answer in time, or the server's settings change meanwhile, the line says so and the command is back in the field. **Zamknij** removes such a line. What you type goes to the bot's operator through your instance.

**Polls.** What you type after `/ankieta` is the question. Fill in two to ten answers, each with an emoji if you like; drag one by its grip with the mouse, and remove one with × while there are more than two. Choose how long the poll runs, from one hour to a week, and whether several answers may be chosen, then select **Wyślij ankietę**. A refusal stands under the field it is about.

To vote, pick an answer on the card, or several where the poll allows it, and press **Zagłosuj**. **Pokaż wyniki** shows the results without voting. After voting, **Zmień głos** lets you pick again. Point at an answer in the results to see who chose it. The author and moderators end a poll with **Zakończ**, which asks first. Polls work the same way in threads.

### Act on a message

- Hover over a message for the toolbar over its top-right corner: quick reactions, the emoji picker, then reply, thread, edit, pin and delete where the message and your permissions allow them. In a window narrower than 768 px a dots button on the message opens the same actions, with their names, as a sheet at the foot of the window.
- Right-click a message, or press the menu key on one of its controls, for the message menu: the toolbar's actions without the reactions, **Pobierz** on a file, **Kopiuj tekst**, copying a picture or its address, and **Kopiuj identyfikator** in developer mode.
- Reactions are chips under the message; a click toggles your own. The quick reactions and **Często używane** in the pickers start from the emoji you used last on this device, kept for each server address.
- Editing happens in place, across the whole width of the message: Enter saves, Escape or **Anuluj** leaves, and a refusal keeps the editor open with your words.
- Deleting asks first and waits for the server's answer.

Messages in a [thread](threads.md) look and behave as they do in the channel.

### Pictures, sound, video and files

- **Pictures** show in the message at their own shape, at most 400 × 300 px. Several sent together make a grid of squares, three across or two in a narrow window. Click one, or an avatar on a profile, to open the viewer. It steps through the pictures of that message with Left and Right, zooms with the wheel or Up and Down, moves a zoomed picture as you drag it, and closes with Escape. A right click or the menu key offers copying the picture or its address, saving it and opening it in the browser. The viewer loads pictures from this instance, and a GIF from its provider when you save or copy it, each up to 16 MiB.
- **GIF, animated WebP and silent videos** in link cards play by themselves while they are in view. They stop when the window is hidden or loses focus and with **Ogranicz animacje**.
- **Sound and video** in a channel message or a thread plays in its card: play and pause, a waveform or bar to seek, the time, mute, volume and, for a video, **Pełny ekran**, which Escape leaves. Sounds up to 12 MiB are fetched when their message comes near the view, for the waveform and the length. A file is fetched when you press play and plays while it comes, up to 25 MiB of sound or 100 MiB of video. Several can play at once, and during a call their sound goes into the call's output. See [sound and video in messages](media.md#sound-and-video-in-messages) for formats, keys and limits.
- **A YouTube video** plays in the card of its link once you press its picture. It goes on while you scroll or look at a call, and ends when you leave the channel, close the thread, or the message loses the link. Click the player, or press Enter on its card, to give it the keyboard; Escape takes it back. The wheel over it scrolls the messages. Its own full-screen button fills the window, and Escape leaves. A Vimeo link opens in the browser. See [YouTube videos in messages](media.md#youtube-videos-in-messages).
- **Download** with the button on a file's card or under a sound or video. The button shows the progress, then a check mark. Press it again on the way, or choose **Anuluj pobieranie** in the message's menu, to cancel; nothing is left of the file. The app saves files of any size in the system's downloads folder, three at a time: the Downloads known folder on Windows; on Linux `XDG_DOWNLOAD_DIR` or its entry in `user-dirs.dirs`, else `Downloads` in your home directory; on macOS the Downloads folder. A name already taken gets a number. Nothing opens by itself; check the source before you open a download.

## Inbox, schedules and events

The header bell opens the inbox, on a server and on the Friends page. The calendar row over the channels opens the server's events.

### Inbox

**Powiadomienia** opens as a card beside the bell. The header shows the unread count, capped at 99+, and **Przeczytaj wszystkie**. The tick marks one row read and the bin deletes it at once, without a confirmation. Click a row, or press Enter on it, to open its channel or event; this marks the row read too. **Dołącz do serwera** joins an invited server straight away. **Pokaż starsze** loads older pages below the rows already loaded. Up and Down move through the rows. Escape or a click outside the card closes it.

The second tab, **Zaplanowane**, shows how many scheduled messages you have, failed ones included, and lists them across all servers and conversations. See [live updates](live-agenda.md).

### Schedule a message

Type `/zaplanuj` in a channel, a thread or a plain conversation, with or without a time such as `jutro 9:00`, `pon 18:00` or `za 2 h`, or choose **+ → Zaplanuj**. A right click or a held finger on the send button, or the menu key on it, opens **Wyślij później** with today at 18:00 until 17:00, tomorrow at 9:00, next Monday at 9:00 (not on a Sunday) and **Wybierz termin…**, which opens the calendar.

- The calendar has a month grid, a time field and a note that says when the message goes out. Weeks start on Monday. Click a day or use the arrow keys, Page Up and Page Down. Type the time as `H:MM`, or press Up and Down to move it by 15 minutes.
- A message can go out from one minute to 30 days ahead.
- Times use the system time zone shown below the field. Restart after changing your OS time zone. If the system zone cannot be identified, the app uses UTC. On a clock change, a time skipped by the change moves past the gap and a repeated hour means its first occurrence.
- The time stands as a chip in the field's row, or on a strip over the box when the field is narrower than 640 px or holds code, and the send button reads **Zaplanuj** until the chip's × drops the time. Sending schedules the words, the draft's files once every one is uploaded, and the reply. They leave the field only when the server keeps the message; a refusal keeps them all and says why.

While any of your messages wait to go out to the channel or conversation on screen, a bar over the field counts them and says when the first one goes, as in "2 zaplanowane na tym kanale, jutro o 9:00". The count includes replies in the channel's threads and leaves out failed messages. **Pokaż** opens the list for that place. When nothing waits, a message that did not go out is in the inbox's **Zaplanowane** tab.

The list groups messages by day, soonest first, with **Nie wyszły** last. Each row shows the time, up to two lines of the text, and where it goes with its files or the reason it failed. On a hovered or focused row, or under the text in a narrow list:

- The send button delivers the message at once.
- The pencil edits the text; the files stay. To replace them, delete the message and schedule another.
- The clock opens the calendar with the time the message has.
- The bin asks first.
- A failed message offers **Skopiuj treść**, the bin, and the send button when its failure allows another try.

A message changed elsewhere is refused and the list is read again. Escape closes the open question, calendar or edit first, then the list. Under 768 px wide the list is a sheet at the bottom of the window.

### Events

The events list shows coming and running events beside the channels, soonest first. Each row shows a calendar leaf, the name, the time, the place and the seats, and marks **Trwa**, **Zapisano** or **Na liście**. **Nowe** appears if you may create events. Click a row, or press Enter on it, to open its card.

- **The card** shows the date on a calendar leaf, the name, the day and hours in your system time zone, and the place. A web address as the place opens in the browser. While an event runs, the card says since when, how many people are on its voice channel and how many who signed up are not there yet. A message that announces an event holds the same card, in the channel and in a thread.
- **Signing up.** The foot shows up to three people who signed up, the seats or your place in the queue, and one button: **Zapisz się**, **Zapisano** (press again to sign out), **Na listę rezerwową**, **Na liście** (press again to leave) or **Dołącz do** the event's voice channel. A refusal is worded under the card. An event you can no longer open says **Tego wydarzenia już nie ma**.
- **Managing.** The creator and anyone who manages events see **⋯** on the card, with **Edytuj** and **Odwołaj wydarzenie**. Cancelling asks first, and cancelling a series affects future dates. The app checks the occurrence and revision again before it submits; if either changed, reopen the event and try again. The API does not offer an atomic revision check.
- **The form.** **Nowe**, **Edytuj** and `/wydarzenie` open a form with the name, a voice channel or another place, the day up to a year ahead, start and end times, a description, seats from 1 to 999, repeat and an optional announcement channel. An end at or before the start falls on the next day. Outside voice channels an end is required. Each refusal stands under its field. A new time is saved with the system zone, which also sets recurrence across clock changes; an edit that keeps the time keeps the event's zone.

An event notice from another server switches to that server first, then opens the card.

## Activities

Choose **Aktywności solo** from the tile at the foot of the server column to open the activity picker. The activities button in the bar of a voice channel's call opens the channel's.

- **Your own activity** opens in a window you can move, resize, enlarge, hide or show full screen. While it runs, a row in the rail's footer above the call dock shows its name and whether it is in a window, enlarged or in the background. Select the row to minimise the window or to bring it back; the cross beside the row closes the activity. The window floats over private conversations too.
- **An activity in a voice channel** sits on the call stage with the people under it, and its controls and the host's menu join the call bar. Out of view it runs on, and the dock leads back to it. Your own activity runs beside a call's; starting one never closes the other.
- **Settings.** The activity's settings set the game audio and, in a call, the call volume; they also keep the full-screen dock at the edge and reload the activity.
- **Pages.** HTML and JavaScript activities run in the browser engine beside the app, in a frame with the web's limits, and never see your session's cookies or tokens. On Windows, on macOS and in the deb, the rpm and the Arch package the engine always runs in Chromium's sandbox, and the AppImage uses it where the system allows it. A page gets held keys, up to ten fingers with scrolling and pinching, pointer lock, `<select>` lists, its own full screen, copying to the clipboard and what you paste. What it keeps in its browser storage is gone when it closes; what it saves through Stellarr stays. Its sound plays in stereo, on the chosen speaker or in a call's mix.
- **Microphone and camera.** An activity that wants your microphone's level or your camera asks first, and each has a Stop button beside the activity's controls. It never gets the sound itself, and the app draws cameras over the page, which cannot read them.

Cards the desktop cannot run say why. See the [activities guide](activities.md) for supported packages, the engine's limits and controls.

## Direct messages and encryption

Choose the speech bubble at the top of the server rail to open **Znajomi**.

### Friends

- The tabs **W sieci**, **Wszyscy**, **Oczekujące** and **Zablokowani** list friends, requests and blocked accounts. Arrow keys, Home and End move between tabs. The search field filters friends and blocked accounts but not requests.
- A friend's row opens a message or starts a call. Its ⋯ menu removes or blocks the friend after a confirmation, and holds the call below 768 px.
- **Dodaj znajomego** sends an invitation by username and says whether it was sent, is already waiting or was refused.
- From 1200 px, friends who are online appear in a column on the right.
- Click a person to open their card: the profile, the one relationship action it waits on and a message field. A message sent from the card opens the conversation first. An unlocked encrypted conversation takes it at once; a locked one keeps it in its field for you to send.

### Conversations

The messages rail lists your conversations with the person's presence, the last message, when it was sent, the unread count, a lock for encrypted conversations and a phone while a call is waiting. The last message of an encrypted conversation can be read in the list once this device holds your account key. The pen in the rail header opens **Wszyscy** with the search ready for a name, and a server tile goes back to that server. During a call the call dock sits at the foot of the rail. On narrow windows the list button opens the conversations and servers.

A conversation's header shows the person's face, name, a lock when it is encrypted, and their presence and status. Its buttons are the call, the camera, the inbox's bell and the profile; under the pointer each says what it does. The camera starts the call with your camera on; during the call it turns the camera on or off. In a locked encrypted conversation the call and the camera ask for the keys first.

The profile shows beside the conversation from 1024 px and opens by default from 1440 px. Opened or closed there, it stays so in every conversation and after a restart. In narrower windows the face, the name or, from 768 px, the profile button opens it as a drawer. It holds the encryption controls below and **Pełny profil**, which opens the card.

Messages look and work as in a channel: formatting, links, spoilers, code, server emoji, pictures, sound and video. Older messages load as you scroll up. A message that is only a GIF's page shows the GIF when the account allows GIPHY. Other links get no preview card, and private messages have no reactions, replies or edits. Right-click a message for **Pobierz**, **Kopiuj obraz**, the address of a plain picture and **Kopiuj tekst**. What arrives in the open conversation is marked read at once, also while you read further up.

The field works as a channel's, with its formatting bar, code mode and emoji. **+** and `/` offer the commands that work there: **Plik**, **Zaplanuj** in plain conversations only, **Kod** and **Spoiler**. Drop up to ten regular files or paste a copied picture. Each file goes up as soon as it is added, and the message can be sent once all of them are on the server. Direct conversations have no voice messages.

A new conversation starts with the person's face, name and a sentence on how its messages are stored. In a plain conversation the server can read messages and files. If the server's reply to a scheduled message is lost, check the list behind **Pokaż** before you submit it again.

### Turn encryption on

1. In the profile, turn on **Szyfrowanie end-to-end** to request encryption, or to accept a request. **Włącz szyfrowanie** at the start of a plain conversation requests it too. Your contact's open request is a card in the history with **Potwierdź** and **Nie teraz**. Your own offers **Anuluj prośbę**, which takes it back at once. Both participants must agree. While a request waits, messages, files, scheduled messages and calls go on unencrypted. Earlier plaintext messages stay plaintext.
2. If the account needs a key, a step shows a new recovery code. Save it privately, tick **Mam kopię tego kodu poza Stellarr** and choose **Aktywuj kod**. This code is separate from the backup codes of a second step.
3. Choose **Kod bezpieczeństwa** in the profile and compare the twelve groups of five digits with your contact over another trusted channel. Choose **Liczby są takie same** only after they match. This device keeps the match, and the profile row then says **Zweryfikowany** with the date.

Each change to encryption appears as a line in the history: requests, switching on or off, a device added and changed keys. After changed keys, the line offers **Porównaj kod**.

### Unlock on this device

An encrypted conversation opens with the account key kept on this device. **Sprawdzam…** stands in place of the field meanwhile. Without a kept key it stays locked behind **Odblokuj rozmowę**, or **Odblokuj** on the block of messages this device cannot read. Enter the 64-hex-digit recovery code and select **Odblokuj**. Spaces and hyphens are accepted.

- Failed attempts count against the server's limit, and after a wrong code the step says how many are left. Avoid guessing: a wrong code on the last attempt deletes the backup.
- After one unlock, other encrypted conversations open without the code. Unlocking also registers this session as one of your encryption devices.
- A backup still under the old six-digit PIN asks for the PIN in six boxes and moves to a recovery code in the same step. The backup made then includes the old private key for history, and your contacts see a changed safety code.
- Without the code or the PIN, **Nie mam danych do odzyskania** explains the cost and creates account keys anew. Your other encryption devices are revoked, history under the lost keys cannot be recovered, and safety codes have to be compared again.
- On Windows, on macOS, and on Linux with a running secret service, the account key stays sealed on this device until you sign out. Elsewhere it stays in memory until you sign out or quit. After each update macOS asks once for your login password so that the app can read its key: choose **Always Allow**. See [keys kept on this device](direct-security.md#keys-kept-on-this-device).

### Write under encryption

- Attach up to ten regular files, each up to 64 MiB, subject to server policy. Each goes up as soon as it is added, sealed on this device first, under a key of its own that travels inside the encrypted message. Escape cancels sending until the message is submitted.
- Pictures up to 16 MiB, sound up to 25 MiB and video up to 64 MiB show and play in the message. They are opened in memory and nothing of them is written to disk in the clear. **Pobierz** saves a file to the downloads folder, up to 64 MiB. Locking the conversation does not remove saved files.
- Encrypted conversations cannot be scheduled.
- If a message's acknowledgement is lost, the client posts it again twice on its own. If it still has none, check the conversation and press Send again only if needed. See [account changes and reconnects](direct-security.md) for when the client locks a conversation.

There is no button for a new conversation key, and opening a conversation never makes one. The next message or encrypted call does, when the conversation has none yet or the current one no longer covers every key of the two accounts and their devices, for example after one of you signs in on another device. When someone else's key came first, the client reads the keys again and tries again, up to four rounds, and then shows **Klucze rozmowy wciąż się zmieniają. Spróbuj ponownie.**

### When a safety code changes

If the numbers differ, choose **Liczby się różnią**. While encryption is on, sending to that person and starting a call with them then stay blocked, across restarts, until you compare again and confirm a match.

When your contact's account key changes after you confirmed the code, the client locks the conversation. It opens read only, with the messages sent under a code you confirmed, until you compare and confirm the changed code in **Kod bezpieczeństwa**. Stop if a code changes unexpectedly. If you never compared the code, the client follows the changed key: the conversation stays open and **Kod bezpieczeństwa** shows the code to compare.

### Turn encryption off

- Turning the switch off asks before it turns encryption off, or takes back your own request at once. A contact's request can be left waiting.
- If your contact switches encryption off, also while the app is closed, choose **Zdecyduj, czy kontynuować bez szyfrowania** in place of the field and confirm with **Wyłącz** before anything goes out unencrypted. This device remembers which conversations were encrypted on it and keeps your answer across restarts, until encryption is on again. With a contact whose safety code you compared, your own new request also takes the answer back.
- **Odblokuj** on the block of earlier encrypted messages opens them after switch-off, read only, with the recovery code. The client checks up to 4,096 key epochs. Old messages need a matching current or archived account key.

### Encryption in the settings

**Szyfrowanie** in the user settings shows the recovery code's state, the people with encrypted conversations, where this device keeps the account key and the devices holding keys. Its steps open as dialogs over the pane.

- **Odblokuj** opens the backup with the recovery code, or with the old six-digit PIN to move a PIN backup, and keeps the account key on this device. A wrong code names the attempts left.
- **Wygeneruj kod zastępczy** makes another code from the key kept on this device. Save it, tick **Mam kopię tego kodu poza Stellarr**, enter your current password if the account has one and choose **Aktywuj kod**. A refused password keeps the code on screen for another try.
- **Nie mam dostępu** explains the cost, then creates account keys and a recovery code anew. It asks for a fresh second step, or a provider sign-in, in place.
- **Usuń klucze** on another device asks for confirmation and signs that device out.
- While a call is on, the pane refuses code and key changes. While you share your screen, codes are not shown.

## Voice and video

Select a channel marked with a speaker, or the call in a conversation's header. Every call begins with your microphone open: in voice activity mode the others hear you as soon as you speak, and in push-to-talk mode while you hold the talk key. To join without being heard, press the microphone in the dock while the call connects. A call needs no microphone: without one, or when the system keeps it from the app, you join all the same, hear the others and are shown to them as muted. Try yours under **Głos i wideo** first. Use headphones to limit echo.

An incoming call rings and shows a banner at the top of the window with the caller, **Dzwoni do Ciebie** and round answer and decline buttons. It stays over any open conversation until the call is answered, declined or over; only a card of the encryption covers it. Answering connects at once. If the conversation is still locked, or its safety code changed or was reported as different, the conversation opens instead so you can unlock or compare first.

### The call dock

The dock sits above your account row, on the server rail and on the messages rail:

- up to three other people's faces with the current speaker first, the room's name, and the call time or a word about a problem;
- hang up, then the microphone, sound, camera, screen and soundboard buttons. Each says what it does under a resting pointer, and the call's time tells the connection's quality and ping.

Beside the call's own room the dock is its first line alone, as the room's bar has the buttons. Below 768 px it moves into the navigation drawer.

The words mean:

- **Połączenie niestabilne**: the connection broke and does not work again yet, or somebody's sound does not arrive.
- **Ponowne łączenie…**: the connection to the server is lost. The call goes on for as long as the media server keeps it and takes its seat again by itself. A call that loses its media session opens a new one by itself too, and the microphone, camera and screen go on through it.
- **Brak połączenia audio**: the call failed. Select the voice channel again to join it anew; if that fails too, its room says why and offers to reconnect or to copy the diagnostics. Hanging up leaves the call.

While the room shows something else, the dock also carries the notice of a private call that failed, of a seat the server ended, of somebody's sound that does not arrive and of a microphone, camera or screen that failed in a call that goes on. What lasts stays there until it is over. What has already happened, such as a camera that did not open, goes after 12 seconds, or once the pointer and the keyboard have left it; the call's room still says it.

While no microphone opens, nobody hears you, and the notice says so until one does or you press **Ukryj**. In a narrow window the channel on screen says it once. Allow the microphone in the system's settings, plug one in or choose another: the app tries again every few seconds, and at once with **Spróbuj ponownie** or the struck-through microphone button. As soon as one opens you are heard, with the unmuting sound, unless you muted yourself in the meantime. A call without a speaker goes on and says so too.

When a moderator moves you to another channel, the call goes with you. Your mute, camera, shared screen and volumes stay, and the call's time starts again. If the other channel does not take you, the call ends and says so.

A private call also stays when the other person leaves it, and calls them until they come back or you hang up. Opening private messages from a server room leaves the call as it is; only a screen you share stops, before the messages side shows a recovery code or a safety code. Message sounds and another person's ring play during a call; see [notifications](notifications.md).

### The call's room

Joining a voice channel opens the call's room, beside the rail and the members, and a private call has its conversation's room until it ends. Choose another channel to leave the room; the call goes on in the dock, with the sound of a screen you watch. The joined room in the list and Ctrl+Shift+U bring it back. Escape never closes it.

- **The bar** has the microphone, sound and camera in one group, the screen and activities in the next, then the soundboard and hang up. The buttons answer from the moment you join: a screen you share before the call is up is shown once it is. Turning off what you hear leaves your microphone as it is. While an activity runs on the channel without you, the activities button is **Dołącz**. Inside the activity the button gives way to its own controls.
- **The arrows** beside the microphone, camera and screen open menus for audio quality and noise reduction, and for the camera and screen presets. A video preset applies at once, also while the camera or share runs. **Więcej ustawień dźwięku** opens **Głos i wideo** in the user settings, which takes the room's place until you close it.
- **The right end** has **Tryb kinowy**, which hides the room's header and the members and gives what has the stage all of the room, **Pełny ekran** and, in a channel, **Otwórz w osobnym oknie**. Someone who may manage the server also finds **Zaproś na kanał** there. When the room is 920 px wide or less, these and the soundboard move into **Więcej opcji rozmowy**, except the window of its own, which is not offered there. In place of the arrows, that menu's **Mikrofon** and **Kamera** open **Głos i wideo**.
- **The soundboard button** opens the server's sounds in a small panel at the button itself. Click a sound to play it to the room; rest the pointer on it to read a name its pad cuts. A board of 13 sounds or more has a search. The speaker button in the panel's head shows the volume you hear the sounds at. If you manage the server, **Zarządzaj dźwiękami** opens its **Soundboard** pane.

Escape, a click elsewhere or the button that opened it closes a menu or the soundboard. With the keyboard, the first arrow key goes to the choice in force, the next ones change it at once, and Escape returns to the arrow that opened the menu.

### The stage

The stage shows every participant and shared screen at once and scrolls when tiles reach 150 px. Pictures show at the size each person sends them, and your own camera and screen at the size they are captured.

- Select a person to give them the stage, with the others in a strip under it. **Siatka** returns to the grid.
- **Oglądaj** watches a shared screen and gives it the stage; **Przestań oglądać** stops it. A watched screen plays its sound, with the sharer's volume over the picture, or says **Bez dźwięku** when it has none. Beside its name it shows who watches it.
- **Obraz w obrazie** on a watched screen pins it in a small window over the others, which you move by dragging it and resize by its edges. With a finger, tap it to see its close button. **Otwórz w osobnym oknie** moves a channel call's stage and call bar into a window of their own, and closing it brings them back.
- The three dots on a person's tile open the same menu as a right click: their volume, **Bramka**, which mutes their voice between words, and **Odszumianie**, which cleans it of noise. They change only what you hear, and the app keeps them for each person and for your account.
- A tile also shows the emoji of a sound its person plays from the soundboard. In an encrypted call it says when their sound or picture cannot be decrypted.

In a direct call the other person fills the stage with the call time, and you sit in the corner. **Czat** in the conversation's header opens the conversation beside the call: a 320 px column, or below 1024 px a drawer that closes with ×, Escape or a click beside it. Messages that arrive while it is closed stay unread and are counted on the button. The face and name in the header open the profile in the same place. Server voice channels have no chat beside the call.

### Camera, screen and sound

- **Włącz kamerę** turns the camera on for everybody in the call as soon as it opens; there is no preview first. To see yourself before that, use the camera's check in **Głos i wideo**. While it opens, the button says **Włączam kamerę**. A camera that does not open, or gives no picture, says why, and the others see nothing of it. When you choose another camera while one is on, the first goes on until the other gives a picture; if it does not within 12 seconds, a notice says so and the first stays.
- **Udostępnij ekran** asks which screen or window to share: on Wayland in the system's own picker, elsewhere in a list. Check the source before sharing: a full desktop can expose private messages, credentials and notifications.
- **Z dźwiękiem**, in the panel at the arrow beside the screen button, adds what other programs play to the next shares, of a window as well as of a screen. On a narrow window it is **Dźwięk ekranu** in **Więcej opcji rozmowy**. All programs are heard, also when you share one window; only on Windows is this call among them. Microphone mute does not stop that audio.
- The camera and a shared screen can run together and stay active until stopped, also after you leave the call's room. Use the lit camera or screen button in the dock or the call bar, or Ctrl+Shift+X, to end capture.
- Every voice setting is saved as you change it: on this computer, and on your account for the web and your other computers, except the chosen devices and the microphone's mode.
- A microphone or speaker chosen during a call takes over once it is open, and you are heard on the one before until then. A microphone that does not open within 5 seconds says so and leaves you on the one before.
- A saved microphone, speaker or camera that will not open, or one that goes away during the call, gives way to the system's device and the call goes on. A call on the system's own device follows it when a device is plugged in or out; a chosen one stays.
- Voices are mono Opus at 48 kHz. The sound of a shared screen is stereo, at the web's 160 kbps.

See the [media guide](media.md) for privacy, source selection, quality and platform details.

### Encrypted calls

Unlock the conversation before calling or answering. A call starts with the conversation key the next message would use, made then if needed. The client rechecks the key directory and waits for the expected peer to confirm the same encryption mode. Media travels over DTLS-SRTP through the Stellarr media server, and encrypted calls additionally protect each audio, camera and screen track with SFrame. A locked or changed key never triggers a plaintext retry.

- When the conversation's keys change during the call, for example after one of you signs in on another device, the call takes the key the next message would use. A key the call cannot have, for example while a changed safety code waits for your review, leaves it on the key it has.
- Switching encryption off leaves an encrypted call encrypted on the keys it has.
- **Połącz ponownie** on the notice of a private call that has ended takes the conversation as it is by then. Where encryption is on, the call is encrypted, and a locked conversation has to be unlocked first. Where it was switched off, the call starts only once you agreed to go on without encryption.
- A plain call follows its conversation into encryption without leaving the call. Without a key for it, for example before the recovery code has opened the account on this device, it stays plain. It then follows once you open the conversation here, and until it does, nothing calls it encrypted. While one side encrypts and the other does not, neither hears the other.
- Going to the friends list or another conversation leaves the call on.
- A change of this account's keys, or of the peer or track identity, ends the call. A lost connection to the server does not, and the call goes on with the keys it has.

### Shortcuts

| Shortcut with the window focused | Action |
| --- | --- |
| Ctrl+Shift+M | Turn the microphone off and on |
| Ctrl+Shift+E | Turn what you hear off and on |
| Ctrl+Shift+H | Leave the call |
| None until you choose one | Turn the camera on and off |
| None until you choose one | Hold to talk in push-to-talk mode |
| Ctrl+Shift+U | Open the call's room |
| Ctrl+Shift+X | Stop outbound video and shared system audio |

Change them under **Skróty klawiszowe**, and the talk key also in **Głos i wideo**. The talk key may be a single key; while a text field has the keyboard, a single key types as usual instead. It works whatever is open, except in a field for a password, a code or another secret. The microphone, sound, camera and leaving shortcuts work from the moment you join, whatever the window shows. Ctrl+Shift+X and Ctrl+Shift+U are fixed.

To use the talk key while another program is in front, such as a game, look at **Poza oknem Stellarr** under **Skróty klawiszowe**. On Windows and on Linux with X11 it is on from the start. On macOS and Wayland turn it on there, and the system asks you first. A second switch does the same for muting the microphone and the sound; leave it off if another program you use has Ctrl+Shift+M or Ctrl+Shift+E. Choose a talk key you do not type with, such as F8: during a call, every use of it in another program opens the microphone. Stellarr checks only these keys, only during a call, and does not record what you type. What each system lets it do is in [voice and video](media.md#shortcuts-in-other-programs).

### What video needs

Video runs the FFmpeg the packages carry beside the app. See [video support](../packaging/README.md#video-support) for what it holds, how the client finds an FFmpeg and the capture drivers. Linux portal sharing also needs PipeWire and GStreamer. Media prefers UDP and can fall back to direct IPv4 ICE-TCP, then to the instance's TURN relay during setup. See [connection fallback](media.md#connection-fallback).

## Settings and moderation

### User settings

Choose the gear beside your account at the bottom of either rail. The panes stand in two groups, **Konto** and **Aplikacja**, with **Wyloguj się** at the bottom. Below 768 px the settings fill the window and the panes become a row of tabs under the title. Switches and choices save on their own; if the server refuses one, it goes back and the reason appears under its row. Typed changes wait in a bar at the bottom until you save them or choose **Przywróć**. Until then the settings stay open: a try to leave shakes the bar and turns it to the warning colour. Ctrl+Z and Ctrl+Shift+Z take back and repeat what was typed, except in passwords and codes.

- **Profil** shows a card as others see you, then your display name, pronouns and bio, with limits of 64, 32 and 2000 characters. The bio toolbar adds bold, italic and links around the selection and inserts emoji. Click the avatar to choose a picture and place it on the crop card: drag it or use the arrows, zoom from 100 to 300 %, or choose **Zachowaj oryginalną animację**. A background is sent and removed at once.
- **Logowanie i bezpieczeństwo** and **Sesje i urządzenia** are described [below](#your-account).
- **Szyfrowanie** is described under [encryption in the settings](#encryption-in-the-settings).
- **Prywatność** controls direct messages from server members, friend requests and whether others see your presence. It lists the people you blocked, each with **Odblokuj**, and shows the GIPHY switch when the server uses GIPHY.
- **Wygląd** opens on the app in miniature, and every choice shows there and in the whole app at once and is saved to your account by itself: six themes, brightness by the system, dark or light, the accent colour, high contrast, message size and density, and **Ogranicz animacje**. **Pełna paleta** changes any of a theme's 18 colours and makes the result your own [custom palette](custom-themes.md), **Edytuj CSS** takes it as CSS variables, and **Plik motywu** saves it to a file or reads one. **Motyw z BetterDiscord** takes the colours, the accent and, if you ask for it, the wallpaper from a theme's file, link, name or GitHub repository. **Przywróć domyślne** at the end puts everything back and keeps your own palette. A choice the server could not take stays on this device and goes up with the next one.
- **Tapeta** in the same pane takes a PNG, JPEG, GIF, WebP or AVIF file of up to 25 MB and lies behind the whole app; only you see it. The app sends its first frame as a WebP with a longest side of 2560 pixels, so nothing else the file carried goes along. **Przyciemnienie** and **Rozmycie** show their change behind the settings as you move them. The wallpaper is hidden in high contrast and while you share the screen through Stellarr.
- **Język** changes the interface's language and turns on the translation of messages into Polish or English. The app then fetches the model for the chosen language from your server, under 40 MB, and shows how far it is. Both choices go with your account. **Tłumacz automatycznie** is this device's and waits for the model.
- **Powiadomienia** shows a table of what reaches you and lists your muted channels under **Wyciszone kanały**, each with **Wyłącz wyciszenie**. See [notifications](notifications.md).
- **Dźwięki** sets your own join sound, which **Posłuchaj** plays, the sounds of people joining and leaving, and the soundboard volume.
- **Głos i wideo** works in a call and outside one: the microphone, speakers and camera, voice activity or push to talk with its key, sensitivity, gain, gate, noise reduction, echo, automatic gain, quality, the playback profile and equaliser, and **Przywróć domyślne**. Its checks show the microphone's level, play a test sound and show the camera's picture; the microphone and the camera close when you leave the pane, hide the window or join a call.
- **Skróty klawiszowe** records a call's shortcuts: select a shortcut's keys and press the new ones. Escape keeps the old ones and Backspace clears them. **Poza oknem Stellarr** sets which of them [work in other programs](#shortcuts).
- **Zaawansowane** sets whether the app starts with the system; this applies to the installation, not the account. On macOS it works once the app is in **Applications**. **Tryb dewelopera** adds **Kopiuj identyfikator** to menus. **O aplikacji** says the app's version, whether there is [a new one](#new-versions) and where the log is, and **Zapisz logi…** saves [one file to send](#errors-and-the-log) when something does not work.

The avatar can be up to 4 MiB and the banner up to 8 MiB. A banner, and an avatar sent with **Zachowaj oryginalną animację**, keep the original file, so strip location data before uploading.

### Your account

**Logowanie i bezpieczeństwo** has two-step sign-in, password and email, and sign-in providers. **Sesje i urządzenia** lists active sessions, trusted devices and recent security history. Stop screen sharing before opening either pane. Finish pending sends and leave calls before changing a password, an email address, a sign-in method or a provider link. A change can reload chat on a new session; the settings then stay on the same pane.

- When a change needs proof, the app asks for it first. With a second step on the account, it asks for a code, a recovery code or a passkey. Without one, it asks for the password. A passwordless account signs in again in the browser with one of the providers it is linked to. The app makes the change on the fresh session it is given and signs the previous one out. A sign-in that confirms a different account is signed out again and changes nothing. A dialog left waiting for five minutes closes and cancels the change.
- **Zmień hasło** asks for the current password and the new one twice. Without a password, **Ustaw hasło** sets the first one.
- **Zmień e-mail**, or **Dodaj e-mail** when the account has none, sends a confirmation link to the new address. Open it in a browser, or paste the full link in the app. Keep the link private.
- To add a second step choose **Aplikacja uwierzytelniająca**, **Kod mailem** or **Klucz dostępu**; the way can be changed inside the dialog. A wrong code keeps the dialog open. Save the recovery codes when they appear, with **Kopiuj wszystkie** or **Pobierz plik**. **Gotowe** stays unavailable until you tick that they are saved.
- **Wygeneruj nowe** replaces the recovery codes after a confirmation. **Usuń** removes a method after a confirmation, ends other sessions and revokes trusted devices. The server refuses to remove the last passkey when it is the only way in, and the last method when it requires a second step.
- Linked providers can be unlinked after a confirmation, unless one is the only way in. **Połącz** links a provider that is not linked yet: in the browser, sign in with it, choose **Mam konto na serwerze …**, sign in with your password, then **Wróć do Stellarr** and **Zatwierdź logowanie**. A browser already signed in to the instance skips that page, so nothing is linked and the app says so; sign out there first. An account without a password links providers in the web client instead.
- **Sesje i urządzenia** marks this device and shows each other session's device, address and last activity. **Wyloguj** ends one session at once; **Wyloguj pozostałe** asks first and ends all others. The list refreshes every 30 seconds while the tab is open. If another device ends this session, the app signs out and clears its local cache. The app names itself in the list as `Stellarr-Desktop/<version>` with its operating system.

### Find or create a server

The tile at the foot of the server column offers creating a server and browsing for one.

- **Znajdź serwery** takes an invite code or link with **Dołącz z zaproszenia**, or searches the public servers by name or description. Joining switches to the server.
- **Utwórz serwer** has three steps: the name and an optional description, the first text channel and an optional voice channel, then invite-only or public, the notification default and the join sound. A preview beside the form shows the server's tile, channels and card. **Utwórz od razu** on the first two steps creates the server with what is filled in, unless the two channels share a name. Once made, the app switches to the server and the dialog shows its first invite link to copy.
- **Importuj z Discorda** starts from the first step of creating a server. See the [import guide](discord-import.md).

### Server settings

Choose the pencil button in the rail header to open **Ustawienia serwera**. The panel lists only the panes your permissions can use: **Serwer** (Przegląd, Kanały, Emoji, Soundboard), **Ludzie** (Członkowie, Role, Zaproszenia, Bany, Dziennik zdarzeń) and, for the owner, **Integracje** (Webhooki, Boty). A member who cannot manage anything gets no server settings. Under 768 px the dialog fills the window, the panes become a strip of tabs and fields stand under their names.

Typed changes wait in a bar at the bottom: choose **Zapisz zmiany** or **Przywróć**. Enter in a field does not save. Until then the dialog holds pane switches and closing. The arrows, Page Up, Page Down, Home and End scroll the pane while no field has the keyboard. If your access changes while the panel is open, it moves to a pane you can still use or closes. The server checks every change again and may require fresh authentication.

These ask first: kicking, banning (with an optional reason), deleting a channel, an empty section, a role, an emoji, a sound or the server, handing the server over, a webhook's new address or its deletion, and uninstalling a bot. For a kick, a ban, a handover and the deletion of a channel, a section or the server, the question stays until the server answers and says why when it refuses. The others close at once, and their pane tells of a refusal. Revoking an invite link and lifting a ban happen at once.

- **Przegląd** opens on the card people see with an invitation, which follows the name, picture and description as they are typed. The corner of the description's field, and of a channel's topic, drags it taller, as it does an event's description and a scheduled message being changed. The server's icon is here, up to 4 MiB, and opens the crop card.
- **Kanały** orders the channels. Drag a channel or a section by its grip: the row follows the pointer and the others make room. With the keyboard, Space lifts it, the arrows move it, Space or Enter drops it and Escape puts it back. A move saves at once. If someone changed the order first, the pane says so and reads it again. **Nowa sekcja** and **Nowy kanał** stand at its foot.
- **Emoji** adds server emoji of up to 512 KB, as PNG, JPEG, GIF or WebP, picked, named and saved in the pane.
- **Soundboard** lists the server's sounds in their order. Play one from its row, drag its handle to move it, or choose **Dodaj dźwięk** to pick an audio file. A sound's page shows its waveform: drag either end or the kept stretch, or use the arrow keys on them, to keep up to 15 seconds. During a call a played clip goes through the call's output; its row stops it there and leaves the room's clips playing.
- **Członkowie** and **Role** assign and edit roles. The server checks the role hierarchy.
- **Dziennik zdarzeń** groups changes by day in your local time, newest first, and filters them by person and kind. Open an entry to see the old and new values. **Wczytaj starsze** loads more.

**Nowy kanał** shows the rail as it is with the new row where the channel will sit. Its mark switches between text and voice, the **+** beside another caption moves it there and Enter creates it under the name the rail will show.

### Channel and section settings

**Ustawienia kanału** and **Ustawienia sekcji** open from the rail's cogs, from the channel menu, and from **Edytuj** in **Kanały**. Someone who manages channels gets:

- **Przegląd**: the name, the topic and slow mode for a text channel, the person limit for a voice one, and when a quiet channel leaves the rail, with the rail beside it showing the draft where it lives.
- **Uprawnienia**: each role's exceptions, to inherit, allow or deny. There are none for a single member.
- **Usuń kanał** or **Usuń sekcję** at the foot. A section that still holds channels cannot be deleted: the app lists them and says to move them first.

**Powiadomienia** mutes a text channel for you. For a member who manages nothing, a text channel's settings hold only that. If the channel or section is deleted elsewhere while its settings are open, the panel closes and says so. If the deleted channel was on screen, the first channel left in the rail opens; the rest of the server stays as it is.

**Wyrzuć z kanału** in the member menu disconnects someone from a voice channel, and dragging their row onto another voice channel in the rail moves them there.

### Server owner

Open **Integracje → Boty** to review installations, bot versions, operators and text channel grants, and **Integracje → Webhooki** for incoming webhooks. The [bot and webhook guide](bots.md) covers installation and removal. An incoming webhook's URL can be copied only right after creation or rotation. Stop sharing your screen first. Anyone with the URL can post to the channel. Clear your clipboard history after use.

**Przekaż serwer** in **Przegląd** grants control to another member. On the instance server this includes control of the instance. **Usuń serwer** permanently removes the server's contents, and only after you type its name. The API protects the instance server from deletion. Leave calls first. Both operations clear the local history of the server and reload the available channels. You may need to sign in again with a second step.

## New versions

The app looks for its own new versions, brings them in the background and says so when one is ready, in a row at the foot of the channel list and of the private messages: **Uruchom ponownie**. A press closes the app and opens the new version, signed in as before and with what you had typed. During a call, a recording, an upload or an activity, or with text this device cannot keep, it first says what a restart would cut off. The cross puts the row away until the next start. The sign-in pages have the same line at their foot.

What happens then depends on the package:

- **Windows and the AppImage:** without a press, the next ordinary start opens the new version. An AppImage keeps its file name and its place, which has to be a folder you can write to.
- **macOS:** only at a press, because macOS then asks for your Mac's password before Stellarr can read the saved sign-in. It asks for the microphone, the camera and the screen again too, but the way through **Privacy & Security** is not needed. The app has to be in **Applications**, not in the disk image or in the downloads folder.
- **deb, rpm and Arch package:** **Zainstaluj wersję…** and the administrator's password, which the system asks for. Then the app starts again. Should the package manager refuse the version, the row opens its page instead, to install it by hand.

If the new version does not start, the one before comes back by itself, says so, and leaves that version alone. With these three the app then opens the page of the version before, to install by hand.

**Ustawienia użytkownika → Zaawansowane → O aplikacji** shows how far a version is, when the app last looked and why something did not work, with a button to look, to try again or to open the version's page. A build you made yourself only says that there is a new version. A download waits while you are in a call and goes on where it broke off. On a connection the system calls metered nothing is downloaded until you press. The packages have about 140 to 220 MB, and an update takes about 600 MB of free space until it is done.

**Aktualizuj automatycznie** in the same place switches this off. The app then asks nobody by itself, not even whether there is a new version. **Sprawdź aktualizacje** still looks when you press it, and the row then offers the download.

The app looks half a minute after it starts and every six hours, on GitHub, where its releases are. Your Stellarr server neither hears of it nor decides anything. GitHub sees your network address, as it does when you open a release's page, and that the request comes from Stellarr's app; the request holds no name, no server, no version and no identifier. A new version is taken only with the signature of the project's key, whose public half is in the app, and never when it is older than the one you have.

## Errors and the log

If the connection stops on an error inside the app, the account screens say **Połączenie przerwał błąd aplikacji** and offer **Połącz ponownie**. It reconnects to the same server with the session kept on this device, or asks the server what it offers. **Zmień** at the foot goes back to the address. If the app itself has to stop, a dialog says why and names the log. On Linux the dialog comes from zenity or KDialog, or is drawn by the app where neither is installed. Only a Wayland session with no X server then goes without; the reason is in the log and on the standard error.

The log is `%LOCALAPPDATA%\stellarr\logs\stellarr.log` on Windows and `$XDG_STATE_HOME/stellarr/stellarr.log` on Linux, by default under `~/.local/state/stellarr/`. On macOS it is `~/Library/Logs/stellarr/stellarr.log`. Past 1 MiB it moves to `stellarr.old.log` and a new one starts.

To report a problem, open **Ustawienia użytkownika → Zaawansowane** and press **Zapisz logi…**. The app writes `stellarr-logi-<date>-<time>.txt` to your downloads folder, says so in the same row, and the button becomes **Pokaż w folderze**. For an app that does not start, `stellarr-desktop --logs` writes the same file and prints its path. The file begins with what the app runs on: its version and package, the system, the desktop and whether it uses X11 or Wayland, the sound server, FFmpeg, the graphics card and its driver, the display, the activity engine with its sandbox, and the server's version. The older log and the current one follow. The file stays on your computer until you send it to somebody.

The log holds one line for each of these:

- each start and close, window and graphics errors, the certificate steps, and why the app or a session stopped;
- the connection: when the hub connected, was lost and why, and how long it took to come back;
- calls: joining and leaving, each turn of the connection, the codecs, and one summary of loss, delay and bitrate when the connection ends;
- the microphone and the speaker: that one opened and through what (PipeWire, PulseAudio, ALSA without a sound server, or the system's own), why one did not or broke off, a sound server that went and came back, and a speaker that ran out of sound;
- the camera and the shared screen: which encoder started and why one did not;
- activities and players in messages: opening and closing, a page that did not load, a request that failed with its status or network error, a script error's kind and place, a video that failed with the engine's code, one that waits longer than five seconds for data and when it went on, and a process of the engine that ended.

The log never holds what anyone wrote, names of people, servers, channels, activities, films or devices, tokens, codes, IP addresses, or what a page printed. Your server is called "the server" in it, an address keeps only a known site and the plain parts of its path, and your home folder is `~`. What repeats is written five times in a minute and then counted. A crash's thread and place go in, but its message only when it is a fixed sentence, since a formatted one can carry what someone wrote.

## History, synchronization and privacy

The app keeps the current text channel and three recent channels in memory, up to 1,000 messages each. Live events update the view, and the server's history and change journal reconcile missed updates. A sync reset or a long gap can replace older pages with recent history. Counts, quotes and previews may lag after connection trouble.

After a reconnect the app also asks the server again what you may see. If that answer is lost, the app keeps trying after 1, 2, 4 and up to 30 seconds; you stay signed in, and the local history and a call stay.

A private message, a file, an answer to an invitation or a private call asked for while the connection is lost waits for it. The app then tries to connect about a second after its last attempt instead of after its pause, and refuses what waits only when that attempt fails. A file already being uploaded or saved goes on.

### What sites in links learn

The instance reads the title and picture of a link and keeps a copy, so a card you only look at asks nothing of the site. Playing a YouTube video does: from your press on, YouTube sees what it sees when the web client plays one. That is your network address, the instance's address without the channel or the message, the app's language, and what its player notes about the viewing. It gets nothing of your account. Its cookies and stored data stay in memory and are gone when the player closes.

### What stays on this device

Settings go to a `stellarr` folder under `%APPDATA%` on Windows, `~/Library/Application Support` on macOS, or `$XDG_CONFIG_HOME` or `~/.config` on Linux:

| File or folder | Holds |
| --- | --- |
| `instance.json`, `language-v1.json` | The instance last signed in to and the language last picked |
| `certificates-v1.json` | The server certificates you trusted |
| `window-v1.json`, `layout-v1.json`, `appearance-v1.json` | The window's place and zoom, the panels left open, and each account's theme as last shown |
| `voice`, `voice-participants` | Each account's voice settings, and how each other person sounds to you |
| `stage-v1.json`, `activity-dock-v1.json`, `activity-window-v1.json` | How the call's stage and an activity's dock and window were left |
| `recent-reactions` | The emoji used last, for each server address |
| `translation-v1.json` | Whether messages are translated automatically, and into which language |
| `server-notices` | The versions the notice about an older server was closed for, for each server address |

Sealed files go to `stellarr` under `%LOCALAPPDATA%` on Windows, `~/Library/Application Support` on macOS, or `$XDG_DATA_HOME` or `~/.local/share` on Linux: the account's [encryption keys](direct-security.md#keys-kept-on-this-device) and the safety-code record, a kept [session](direct-security.md#sessions-kept-on-this-device) and the mark of a remembered device, and [drafts](direct-security.md#drafts-kept-on-this-device) with their files. `updates` there, which is not sealed, holds whether the app looks for new versions, when it last did, and a version on its way. The models that translate messages lie in `translation`, each file checked against the hash this version of the app knows. The translations are not stored: they stay in memory, those of a private conversation until you leave it or it locks. The log goes to its own folder, named above, where the lock that keeps one copy running also sits on Linux when `$XDG_RUNTIME_DIR` is unset. Turning on start with the system adds an autostart entry, on macOS a login item.

Channel history stays in memory unless you set `STELLARR_CACHE_DIR`, which keeps it on disk as **plaintext**. Choose a dedicated private directory. Files can contain author details, text, quotes, IDs, reactions, polls, link and attachment metadata and sync cursors. They exclude passwords, session cookies, drafts and private conversations. Restoration follows sign-in and an access check.

### Sign out

Choose **Wyloguj się** in the panel over your account row, or at the bottom of the user settings, and wait for confirmation. Signing out deletes the kept session, the sealed keys and the drafts, and clears the channel cache. The settings files, the translation models, the mark of a remembered device and the safety-code record stay. Check for errors before leaving a shared device. Closing the window or quitting does not sign out: once the app has ended, a session kept on this device stays for the next start, and any other is dropped from memory without a sign-out request. Downloaded files and clipboard contents stay.

### Environment variables

| Variable | Effect |
| --- | --- |
| `STELLARR_LANG` | Selects the sign-in language ahead of everything else when it is `pl`, `en` or `de`, with or without a region such as `pl_PL`; other values are ignored. Without it the app uses the language last picked on this device, then the system's, then English. On Linux the system's is the first of `LC_ALL`, `LC_MESSAGES` and `LANG` that is set, unless it is `C` or `POSIX`, with `LANGUAGE` before it; on Windows it is the display language. |
| `STELLARR_URL` | Prefills the editable instance origin and asks it what it offers before sign-in. Without it the app opens at the instance it last signed in to. |
| `STELLARR_SERVER_ID` | Selects the initial server ID. If unset, the API chooses the default server. |
| `STELLARR_FFMPEG` | Absolute path to an FFmpeg the client tries after the one beside the app and before the system's. |
| `STELLARR_GST_LAUNCH` | Absolute path to a trusted Linux gst-launch-1.0 executable for portal capture. |
| `STELLARR_CAMERA` | A Linux video device path, or a camera's name on Windows and macOS. |
| `STELLARR_CACHE_DIR` | Enables **plaintext** channel history on disk. Leave unset to keep channel history in memory only. |
