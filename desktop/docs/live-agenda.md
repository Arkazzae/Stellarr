# Live updates and scheduled messages

The bell displays the server's unread inbox count, capped at 99. Invitations can appear on every server. Open the bell and select **Wszystkie zaplanowane wiadomości** to see your pending and failed messages across servers and direct conversations. The channel queue and DM clock still show only messages for that destination.

Select an item to see its destination, attachments and delivery time. Missing names fall back to identifiers. Save edits before sending immediately. A failed message can be retried or removed. If a conversation now requires encryption, remove its scheduled message and compose a new one in the secured conversation.

The account queue checks the saved destination, text, state and time again before editing, sending or removing a message. The API can still accept a concurrent change between the check and the write. If a request fails or its reply is lost, reopen the list before trying again.

## What refreshes

The desktop session groups hub changes for 120 ms and requests current data with read-only operations. It refreshes the bell and open inbox page, scheduling lists, event list, event details, participants, bot commands, slash suggestions, pending command result and emoji pickers. Reconnecting requests the open views again. The server supplies the current signup state and the result of an invocation made on this device.

An editor or confirmation stays open during a remote change. Return to the list to see other edits. The client tracks a command result while its dialog remains open. Closing it ends this tracking. A bot's public reply still appears in the channel. The bell count is separate from system notifications.

## Local verification

From the desktop directory, use the repository API built for testing and disposable loopback sessions.

```sh
cargo test --locked -p stellarr-client --test wire
cargo test --locked -p stellarr-client -p stellarr-demo --lib live::
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --test real_api -- --ignored live_agenda discover_join_and_create
```

The two-session test creates, changes and cancels scheduled messages, switches one session to a second server, rejects sending an outdated version and checks event creation. The invitation test covers the global inbox exception. The wire test uses scripted HTTP and WebSocket responses to check coalescing, account and channel boundaries, direct queue filtering, emoji and bot results. Scene tests cover drafts and late replies. These tests do not measure delivery timing on production networks.
