# Encrypted direct messages across account changes

The hub sends `EncryptionAccountChanged` to the account's own sessions without a conversation or key ID. Desktop re-reads `/api/me/encryption` and compares the identity, current device and recovery backup with the state used for setup, recovery or unlocking. Changes in the failed-attempt count or device activity time alone leave the conversation open. A replacement backup has a new update time even if its identity stays the same.

If that comparison fails or takes over 500 ms after the worker starts the check, the client locks the conversation. The independent voice socket stops encrypted media on the account event immediately, even if a later read would confirm the same keys. Rejoin explicitly after checking the conversation. Plain voice rooms are unaffected.

A lost hub connection clears current and historical message keys, interrupts direct transfers, closes the encrypted call and removes decrypted text, attachment names and pending private drafts from the open conversation. The client also discards pending recovery-code changes. Previously saved files in Downloads remain. The safety-code pin remains in memory for the session so an identity change still requires review.

On reconnect, desktop reads the account again if it was in use and refreshes the open conversation's protection state. The hub does not replay missed epochs. Unlock again with the current recovery code. A conversation that was protected before disconnect stays blocked for plaintext sending until explicit confirmation.

## Attachments and retries

Desktop sends up to ten files in a direct message. It rejects duplicate selections of the same path. A file with the same name in a different folder is a separate selection. Each encrypted upload uses a fresh random key and nonce. The client checks the key directory before the first upload and after each encrypted file. The recipient validates each selected image against its authenticated message and decrypts it in memory. Preview data skips the shared image cache. The gallery has no asset URL or Save action for these images. Only **Pobierz** writes to Downloads.

The server checks upload IDs when matching a repeated client message ID. If the final HTTP response is lost, desktop retains the last uncertain send's upload IDs and any sealed envelope in memory. A digest binds these to the original message ID, account-scoped conversation, peer, text and ordered file paths. An explicit retry checks the current encryption state and reuses the same submission. A local file edit alone does not replace the uploaded bytes. Remove the attachment and select it again to send a revised file. Check for an earlier successful delivery first.

## Reproducing the checks

Run from the desktop directory with the local disposable API test setup described in the [README](../README.md#checks-and-snapshots).

```sh
cargo test --locked -p stellarr-client --lib
cargo test --locked -p stellarr-client --test wire account_echo_timeout_and_reconnect_revalidation
cargo test --locked -p stellarr-client --test real_api social:: -- --ignored
cargo test --locked -p stellarr-demo --lib social::
```

The account replacement test uses two independent desktop sessions for the same user and one peer. The second session registers its device before encryption is enabled. Its next backup replacement triggers the account event alone. Tests use loopback sockets and simulated voice controls. They do not measure capture shutdown on physical hardware.
