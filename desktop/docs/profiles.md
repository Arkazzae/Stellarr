# Native member profiles

Click a member in the roster or a message author's avatar or name. In **Znajomi**, click a person in a list or the activity column, or **Pełny profil** in a conversation's profile. The card opens beside the clicked control, or under or over one that is wider than the card, follows it and closes when it leaves the screen. Someone who is not a member of the selected server gets the same card without the server facts. Tab and Shift+Tab move between the message field and actions. Escape or a click outside closes the card and discards its draft; a click outside also does what it was made for, except on the control the card belongs to. In a low window the whole card scrolls. A webhook or a bot has a card of its own: what it is, its catalogue name and who runs it.

The banner uses the person's own picture over their colour, or the built-in identity scene. Each open asks the active server for members and roles. The card displays the highest role and join date only if both requests succeed and the member ID still matches. Friends can also see when the friendship started, and someone in a voice room the room. The top right offers invite, accept and decline, cancel, unblock or edit according to the relationship, and each closes the card. Moderation is in the member menu below. The user's own card and blocked profiles have no message field.

## Member menu

Right-click a roster row, a message author's face or name, a participant under a voice room in the rail, or a person's tile on the call stage. On a focused roster row, rail participant or stage tile, press the menu key or Shift+F10. Each roster row ends with a dots button. It appears on hover or focus, and always on touch screens and below 768 px. Below 768 px the menu opens as a sheet at the bottom of the window. The items and their order follow the web menu:

- **Profil** opens the card beside the row. **Wyślij wiadomość** opens the direct conversation. It is not offered for yourself. The server refuses a conversation with someone you blocked, so for them the item only says to unblock first.
- Roster rows add one friendship item, **Dodaj do znajomych**, **Usuń ze znajomych** or **Odblokuj**, and then **Zablokuj**. No friendship item appears while a request is pending. Menus from the rail, message authors and the call stage leave this group out.
- With the `moderateMembers` permission, **Wyrzuć z kanału** disconnects someone seated in voice and **Wyrzuć z serwera** removes them from the server. With `manageBans`, **Zbanuj** asks for an optional reason of up to 200 characters.
- **Kopiuj identyfikator** appears with developer mode on. Switch it in **Ustawienia → Zaawansowane → Tryb dewelopera** or in the web settings.
- In your current call, the menu for another participant starts with a volume slider from 0 to 200 % in steps of 5, then the switches **Bramka** and **Odszumianie**, as on the web. **Bramka** mutes their voice between words. **Odszumianie** cleans it of noise before the gate. All three change only your playback and are kept for the next call; see [per-person sound](media.md#per-person-sound).

Up and Down move through the items and wrap, Home and End jump to either end, and Left and Right move the slider. Enter or Space runs the selected item or flips the selected switch. The slider and the switches keep the menu open. A click flips a switch on the switch itself, not on its name. Escape or the menu key closes the menu and returns focus to the row. A click outside, scrolling, resizing or leaving the window also closes it. In a window shorter than the menu, the items scroll with the selection.

**Usuń ze znajomych**, **Zablokuj** and the three removals ask first, with **Anuluj** selected. Type a ban reason in the field at the top of the sheet. Once you type, Enter confirms the ban. On an untouched sheet Enter keeps **Anuluj**. The person, their seat and your rights are checked again when you run an item and when you confirm. If they changed, nothing is sent and a notice asks you to open the menu again. The server checks permissions and role rank again. Friendship changes do not open the conversations panel, whether they come from the menu, the card buttons or the card sheet. An action on the card closes it.

## Delivery and privacy

Enter or the send arrow submits the trimmed text. Opening the conversation verifies the returned conversation ID against the peer. The card keeps a separate draft while opening and checks the ID and protection of an already known chat. It can be written on while any conversation is open; that one keeps its own draft. A plain send rechecks the server's block list, peer and encryption state. A message that could not go ends the draft of the conversation it was meant for, so the sender can check it and retry.

An encrypted conversation asks for an unlock first. The card text stays separate from the recovery code. After a successful unlock, read the draft in the DM and send it explicitly. In a conversation that is already unlocked the message goes at once. An unknown protection state, a downgrade from known protection or a mismatched peer prevents automatic delivery. Account security changes and connection loss clear the pending handoff. A manual retry after a lost acknowledgement reuses the message ID and, for encrypted text, the sealed envelope while the conversation key is the same. See [DM security](direct-security.md).

## Checks on 20 December 2026

The native fixture and a production web build used the same six synthetic identities, three messages and profile details. We compared invite, incoming request and blocked cards at 320 × 700, 680 × 680 and 1280 × 800. The native card then had a dots menu. Avatar sampling, shadows, text metrics and focus treatment differ. These earlier captures used plain profile text. See [server emoji and rich bio links](emoji.md) for the later checks. These were local captures on macOS. Check touch, IME placement, accessibility and native window scaling on Windows and Linux.

On Apple M5, macOS 27 arm64, rustc 1.100.0, the code in `efbd67a8` with `ef078164` gave these timings for recording the incoming-request card on CPU in the unoptimized test profile. Each width used ten warm-ups and 100 samples. Measurements include card layout and drawing commands. They exclude the initial banner decode, API requests, rasterization, GPU submission and presentation.

| Width | p50 | p95 |
| --- | ---: | ---: |
| 320 | 17 µs | 17 µs |
| 680 | 17 µs | 19 µs |
| 1280 | 17 µs | 17 µs |

Run from `desktop/`. Set `STELLARR_PROFILE_DIR` to an existing directory to save the nine native PPM images. The last test uses a local Testing API, temporary accounts and Node 24 or later.

```sh
cargo test --locked -p stellarr-demo --lib -- profile social:: roster::
cargo test --locked -p stellarr-demo --lib profile_capture -- --ignored --nocapture
cargo test --locked -p stellarr-client --lib -- e2ee::retry_tests chat_ops::agenda::clock
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --test real_api social:: -- --ignored --test-threads=1
```

The scene tests cover keyboard submission and pointer actions, stale requests, member changes, blocking, protection changes and retry keys. The local API tests exercise membership, plain and encrypted messages and blocked opens through the client. A separate loopback fixture drops the first acknowledgement and compares both encrypted POST bodies byte for byte.
