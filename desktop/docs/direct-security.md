# Encrypted direct messages across account changes

The hub sends `EncryptionAccountChanged` to the account's own sessions without a conversation or key ID. Desktop re-reads `/api/me/encryption` and compares the identity, current device and recovery backup with the state used for setup, recovery or unlocking. Changes in the failed-attempt count or device activity time alone leave the conversation open. A replacement backup has a new update time even if its identity stays the same.

If that comparison fails or takes over 500 ms after the worker starts the check, the client locks the conversation. The independent voice socket stops encrypted media on the account event immediately, even if a later read would confirm the same keys. Rejoin explicitly after checking the conversation. Plain voice rooms are unaffected.

A lost hub connection clears current and historical message keys, interrupts direct transfers, closes the encrypted call and removes decrypted text, attachment names and pending private drafts from the open conversation. The client also discards pending recovery-code changes. Previously saved files in Downloads remain. The safety-code pin remains in memory for the session so an identity change still requires review.

On reconnect, desktop reads the account again if it was in use and refreshes the open conversation's protection state. The hub does not replay missed epochs. Unlock again with the current recovery code. A conversation that was protected before disconnect stays blocked for plaintext sending until explicit confirmation.

## Reproducing the checks

Run from the desktop directory with the local disposable API test setup described in the [README](../README.md#checks-and-snapshots).

```sh
cargo test --locked -p stellarr-client --lib
cargo test --locked -p stellarr-client --test wire account_echo_timeout_and_reconnect_revalidation
cargo test --locked -p stellarr-client --test real_api social:: -- --ignored
cargo test --locked -p stellarr-demo --lib social::
```

The account replacement test uses two independent desktop sessions for the same user and one peer. The second session registers its device before encryption is enabled. Its next backup replacement triggers the account event alone. Tests use loopback sockets and simulated voice controls. They do not measure capture shutdown on physical hardware.
