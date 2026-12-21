# Encrypted direct messages across account changes

The hub sends `EncryptionAccountChanged` to the account's own sessions without a conversation or key ID. Desktop re-reads `/api/me/encryption` and compares the identity, current device and recovery backup with the state used for setup, recovery or unlocking. Changes in the failed-attempt count or device activity time alone leave the conversation open. A replacement backup has a new update time even if its identity stays the same.

If that comparison fails or takes over 500 ms after the worker starts the check, the client locks the conversation. The independent voice socket stops encrypted media on the account event immediately, even if a later read would confirm the same keys. Rejoin explicitly after checking the conversation. Plain voice rooms are unaffected.

A lost hub connection clears current and historical message keys, interrupts direct transfers, closes the encrypted call and removes decrypted text, attachment names and pending private drafts from the open conversation, along with the drafts kept for other encrypted conversations. The client also discards pending recovery-code changes. Previously saved files in Downloads remain. Going to the friends list or another conversation stops neither a transfer nor a call, as on web, which keeps every conversation's keys (`client.ts` 787–795); only history opened with the recovery code closes. Desktop holds one conversation open for sending, so unlocking another takes its place: a call in the first goes on with the key it has but cannot take a new one, and a transfer there fails when its message is posted. The safety-code pin remains in memory for the session so an identity change still requires review. A confirmed code also stays on this device.

Each conversation keeps its own draft and files while another one is open, as on web. Desktop holds them in memory only and writes no draft to disk. An encrypted conversation's draft returns once the conversation is unlocked again, never into the recovery-code field. A change to that conversation's protection or to the account key discards it.

On reconnect, desktop reads the account again if it was in use and refreshes the open conversation's protection state. The hub does not replay missed epochs. Unlock again with the current recovery code. A conversation that was protected before disconnect stays blocked for plaintext sending until explicit confirmation.

A device signed in or removed on either side, or a new account key, leaves the conversation key short of the keys the server now lists. Opening the conversation makes no new key. The next message or encrypted call makes one for exactly those keys, as web does, unless the safety code changed or was reported as different. The hub's notice of changed keys leaves the open conversation open while its safety code stays the one it was opened with, and a conversation key made by the other side opens for reading as it arrives; anything that cannot be followed this way still locks it. A new account key of a contact whose safety code was never compared on this device is followed, as web does (`client.ts` 483–485): the notice, the next message and the other side's new conversation key all go on under the new key without a lock or a new unlock. Once a code was confirmed or reported as different, the new key waits for a review as below. The server refuses a new conversation key when another came first (`epoch-stale`, `epoch-coverage`, `epoch-exists`), and a message whose key is no longer current or no longer covers every key (`epoch-not-current`, `epoch-outdated`), for example after a notice this device missed. Each refusal makes the client read the keys again and try again, at most four rounds, as web does, so a key made elsewhere meanwhile is picked up and used; unlocking does the same when keys change while it reads them. Messages sent before stay readable under the earlier keys.

A message whose request never reached the server is posted again, twice at most, with the same message id, so the server keeps one copy. A server error or an answer cut short is not posted again, as on web, and the composer offers to try again. When encryption was switched off meanwhile, the server refuses the message or its new key (`encryption-off`) and the send fails with **Nie udało się wysłać wiadomości. Spróbuj ponownie.**, as on web. The next message or call reads the keys again, finds encryption off and locks the conversation, which then shows it unencrypted.

Confirming a changed safety code keeps it, as web does, even while the conversation is open. The conversation key made for the earlier code stops sending without ending a call under way, and the next message or call makes one for the new code.

An encrypted call follows the conversation's keys as the web's does (`callCrypto.ts` 108–110, 219–244). The hub's notice of changed keys, or a conversation key the call was not given, makes it ask for the key the next message would use, decided and checked as for a message, while the media goes on. A frame names its key by the top 16 bits of its key id, so frames under every key the call was given keep opening, and its own tracks move to the newer key 1.5 seconds later under fresh key ids with counters from zero. A key that cannot be had, for example while a changed safety code waits for review, leaves the call on the key it has. A call holds at most 16 keys and lets none go. Switching encryption off, a change of this account's keys or a lost hub connection ends it, where web keeps a call when encryption is switched off. Web also looks up a key a frame names that the call was not given (`callCrypto.ts` 259–265); desktop drops such frames until the next notice brings the key.

## Keys kept on this device

After the recovery code opens the account backup, or after setup or a backup change, desktop keeps the validated backup payload on this device. An encryption device key registered by a backup change is kept the same way. Entering the recovery code again always opens the server backup and replaces the kept copy.

Opening an encrypted direct conversation tries the kept key first, without the code. Only when nothing is kept does the conversation wait for the recovery code. A try without the code never reaches the server backup, so it costs no unlock attempt.

- A random 256-bit wrapping key per instance and account goes to the system keystore. On Windows it is a DPAPI blob for the current user in `%LOCALAPPDATA%\stellarr\e2ee`, with no prompt. On Linux it is an item labelled "Stellarr Desktop E2EE" in the default Secret Service collection, such as GNOME Keyring or KWallet.
- The backup payload and device key are sealed with AES-256-GCM under that wrapping key in a `.keys` file. The file sits in `%LOCALAPPDATA%\stellarr\e2ee` on Windows and in `$XDG_DATA_HOME/stellarr/e2ee` or `~/.local/share/stellarr/e2ee` on Linux. Linux creates the directory with mode 0700 and the file with 0600. File and item names are a hash of the instance address and account ID.
- The keystore never receives account or device keys. The file never holds them in the clear. A file copied to another account or instance does not open.

Desktop never unlocks the keystore or shows a keystore prompt. If there is no secret service, the keyring is locked or it does not answer within three seconds, keys stay in memory until sign-out or exit and nothing is written. A kept key that no longer matches the server's account key, for example after a reset elsewhere, is deleted.

Signing out, or the server ending the session, deletes the wrapping key and the sealed file. If the keystore cannot be reached at that moment, the file is still deleted, which leaves the wrapping key useless. Closing the window or switching servers keeps both.

Confirming a safety code with **Liczby są takie same** stores the 60 digits, up to 16 earlier confirmed codes and the time in a `.trust` file beside the keys. The file also records which contact each conversation belongs to and up to 16 public account keys per contact for history. It holds no secret and stays after sign-out, as on the web. When the codes are reported as different, the file keeps that answer without a code in place of the confirmation, and the earlier codes stay. Once a code is kept for a contact, each message opens only under the confirmed code or one confirmed before, as on the web. When the contact's code differs from the confirmed one, or the codes were reported as different, sending and a new conversation key stop with **Zmiana kodu bezpieczeństwa. Sprawdź tożsamość rozmówcy.** and a new encrypted call cannot start until you compare and confirm the code again. Unlocking then opens the conversation read only, like history, with the messages sent under those earlier codes. With no code confirmed before, nothing opens. A call under way goes on. A conversation that reports another contact stays locked.

The **Szyfrowanie** settings page shows whether the account key is open on this device and where it is kept. A reset there (**Nie mam dostępu**) generates the new key and recovery code on this device, seals the backup locally and sends only the public key and the sealed backup with the account password. The server revokes every other encryption device. The new key is kept like any other.

## Sessions kept on this device

With **Nie wylogowuj mnie na tym urządzeniu** checked at sign-in, desktop keeps the session of that sign-in, as the browser keeps its cookie, and the next start signs in with it.

- Each kept session gets a new random 256-bit wrapping key in the same system keystore as the encryption keys, under an item of its own named by a hash of the instance address. On Windows it is a DPAPI blob in `%LOCALAPPDATA%\stellarr\session`. On Linux it is a Secret Service item with the same label as the encryption keys' items.
- The session cookie and the instance address are sealed with AES-256-GCM under that key, bound to the item's name, in a `.session` file beside it: `%LOCALAPPDATA%\stellarr\session` on Windows, `$XDG_DATA_HOME/stellarr/session` or `~/.local/share/stellarr/session` on Linux, with the directory at mode 0700 and the file at 0600. Nothing is written in the clear and nothing is logged.
- Without a keystore nothing is kept, and the next start asks again. That is the case on macOS, on Linux without a Secret Service, and with a keyring that is locked or does not answer within three seconds when the session would be kept. A keystore that does not answer at start leaves the file for the next start.
- Signing out, the server ending the session, a kept session the server no longer takes at start, and a sign-in with the box unchecked delete the file and its key. A file that does not open, or opens to another instance's session, is deleted too.
- The instance last signed in to is no secret. It is written to `instance.json` in `%APPDATA%\stellarr` on Windows and in `$XDG_CONFIG_HOME/stellarr` or `~/.config/stellarr` elsewhere.

## Attachments and retries

Desktop sends up to ten files in a direct message. It rejects duplicate selections of the same path. A file with the same name in a different folder is a separate selection. Each encrypted upload uses a fresh random key and nonce. The client checks the key directory before the first upload and after each encrypted file. The recipient validates each selected image against its authenticated message and decrypts it in memory. Preview data skips the shared image cache. The gallery has no asset URL or Save action for these images. Only **Pobierz** writes to Downloads.

The server checks upload IDs when matching a repeated client message ID. If the final HTTP response is lost, desktop retains the last uncertain send's upload IDs in memory and, for an encrypted message, its file keys and the payload last posted. A digest binds these to the original message ID, account-scoped conversation, peer, text and ordered file paths. An explicit retry reads the keys again and reuses the same submission; the payload is sealed again only when a newer conversation key sends. Before that, an encrypted message whose answer is lost is posted again twice on its own, as on web, without counting toward the four rounds. A local file edit alone does not replace the uploaded bytes. Remove the attachment and select it again to send a revised file. Check for an earlier successful delivery first.

## Reproducing the checks

Run from the desktop directory with the local disposable API test setup described in the [README](../README.md#checks-and-snapshots).

```sh
cargo test --locked -p stellarr-client --lib
cargo test --locked -p stellarr-client --lib e2ee::locker
cargo test --locked -p stellarr-client --test wire account_echo_timeout_and_reconnect_revalidation
cargo test --locked -p stellarr-client --test real_api social:: -- --ignored
cargo test --locked -p stellarr-demo --lib social::
cargo test --locked -p stellarr-demo --lib chat_ops::encryption
```

`social::` in `real_api` includes `encryption_settings`, which drives the settings page against the API: setup, a code change with the kept key, removing another session's device and a reset. The system keystore itself needs a signed-in Windows user or a Linux desktop session with a Secret Service. Run `cargo test --locked -p stellarr-client --lib system_keystore_round_trip -- --ignored` there. It saves, reads and deletes a throwaway item.

The account replacement test uses two independent desktop sessions for the same user and one peer. The second session registers its device before encryption is enabled. Its next backup replacement triggers the account event alone. Tests use loopback sockets and simulated voice controls. They do not measure capture shutdown on physical hardware.
