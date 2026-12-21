# Live updates and scheduled messages

The bell displays the server's unread inbox count, capped at 99+. Invitations can appear on every server. The inbox's **Zaplanowane** tab counts your scheduled messages, failed ones included, as the web does, and lists them across servers and direct conversations. The app reads your scheduled messages once when it connects and again after a reconnect, never on a timer. After that, as on the web, it applies the row each hub event carries: a message that is scheduled, edited, moved or fails arrives as it now is, and one that is sent or deleted goes. That holds for changes you make here and elsewhere, so nothing is read again after your own change. An event that arrives while the list is being read is applied again over what the read returns, so the read cannot undo it. A message changed elsewhere before your change reached it is refused, and the list is then read again. The bars, the inbox's tab and the open lists all show this one list. The channel list shows only the messages for that channel, the bar over a thread's field counts and opens only the replies waiting for that thread, and the bar over a conversation opens only those for that conversation. Opening a list before the first read waits for it and asks again, in case that read was lost; if a read fails, the list says so and the next list you open asks again. When a channel you had not loaded appears, the messages already waiting for it move to its bar.

In a plain conversation the clock opens the web's time popover over the field: a month, a time and the note that says when the message goes out. **Zaplanuj** gives the draft that time without sending it. The time then shows as a chip in the field, or over it when the field is narrower than 640 px, and the send button reads **Zaplanuj** until the chip's × drops the time. A time that has passed or lies more than 30 days ahead is refused at sending, and the words and the time stay.

Rows name their channel, with its server when that is not the server on screen, or the person of a direct conversation. Missing names fall back to the web's wording for a conversation or a deleted channel. If a conversation now requires encryption, delete its scheduled message and compose a new one in the secured conversation.

Each change to a row sends the version the list shows. Text and time go in separate requests, as on the web, so a new text can be saved even within a minute of the send time. The client checks the saved destination, text, state and time again before editing, sending or deleting a message, and refuses the change if the message changed elsewhere. The list is then read again. The API can still accept a concurrent change between the check and the write. If a request fails or its reply is lost, check the list before trying again.

## What refreshes

The desktop session groups hub changes for 120 ms and requests current data with read-only operations. It refreshes the bell and open inbox page, the event list, the open event card, bot commands, slash suggestions, pending command result and emoji pickers. Scheduled messages are the exception: each event goes to the app at once and in order, with its row. Reconnecting requests the open views and your scheduled messages again. The server supplies the current signup state and the result of an invocation made on this device.

An editor or confirmation stays open during a remote change. Return to the list to see other edits. The client tracks a command result while its dialog remains open. Closing it ends this tracking. A bot's public reply still appears in the channel. The bell count is separate from system notifications.

## Local verification

From the desktop directory, use the repository API built for testing and disposable loopback sessions.

```sh
cargo test --locked -p stellarr-client --test wire
cargo test --locked -p stellarr-client -p stellarr-demo --lib live::
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --test real_api -- --ignored live_agenda discover_join_and_create
```

The two-session test creates scheduled messages, changes their text, moves their time and cancels them, checks that the other session receives each scheduled row as the API's list has it, switches one session to a second server, rejects sending an outdated version and checks event creation. The invitation test covers the global inbox exception. The wire test uses scripted HTTP and WebSocket responses to check coalescing, that scheduled events reach the app one by one with their rows, account and channel boundaries, the author's one list for every place, emoji and bot results. Scene tests cover drafts and late replies. These tests do not measure delivery timing on production networks.
