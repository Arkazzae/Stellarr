# Live updates and scheduled messages

The bell displays the server's unread inbox count, capped at 99+. Invitations can appear on every server. The inbox's **Zaplanowane** tab counts your scheduled messages, failed ones included, as the web does, and lists them across servers and direct conversations. The app reads your scheduled messages once when it connects and again after each change the hub reports or you make, never on a timer. A message that is sent, fails, is edited, moved or deleted elsewhere changes the count and the lists without either being open. The web applies the row the hub sends; the desktop reads the list again. The channel list shows only the messages for that channel, and the bar over a conversation opens only those for that conversation.

Rows name their channel, with its server when that is not the server on screen, or the person of a direct conversation. Missing names fall back to the web's wording for a conversation or a deleted channel. If a conversation now requires encryption, delete its scheduled message and compose a new one in the secured conversation.

Each change to a row sends the version the list shows. Text and time go in separate requests, as on the web, so a new text can be saved even within a minute of the send time. The client checks the saved destination, text, state and time again before editing, sending or deleting a message, and refuses the change if the message changed elsewhere. Live updates then bring the row up to date. The API can still accept a concurrent change between the check and the write. If a request fails or its reply is lost, check the list before trying again.

## What refreshes

The desktop session groups hub changes for 120 ms and requests current data with read-only operations. It refreshes the bell and open inbox page, your scheduled messages, scheduling lists, the event list, the open event card, bot commands, slash suggestions, pending command result and emoji pickers. Reconnecting requests the open views again. The server supplies the current signup state and the result of an invocation made on this device.

An editor or confirmation stays open during a remote change. Return to the list to see other edits. The client tracks a command result while its dialog remains open. Closing it ends this tracking. A bot's public reply still appears in the channel. The bell count is separate from system notifications.

## Local verification

From the desktop directory, use the repository API built for testing and disposable loopback sessions.

```sh
cargo test --locked -p stellarr-client --test wire
cargo test --locked -p stellarr-client -p stellarr-demo --lib live::
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --test real_api -- --ignored live_agenda discover_join_and_create
```

The two-session test creates scheduled messages, changes their text, moves their time and cancels them, switches one session to a second server, rejects sending an outdated version and checks event creation. The invitation test covers the global inbox exception. The wire test uses scripted HTTP and WebSocket responses to check coalescing, account and channel boundaries, direct queue filtering, emoji and bot results. Scene tests cover drafts and late replies. These tests do not measure delivery timing on production networks.
