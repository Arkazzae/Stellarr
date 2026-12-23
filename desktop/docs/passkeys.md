# Native passkeys on Windows, Linux and macOS

On Windows the system asks for the passkey. On Linux and macOS the app speaks to a FIDO2 security key in a USB port. On a Mac this means neither Touch ID nor passkeys kept in iCloud: see [the limits](#platform-requirements-and-limits).

Use the instance’s public HTTPS origin, including its nonstandard port if any. The server must have that address configured for WebAuthn. The client checks that the relying party ID exactly matches the instance hostname and binds the signature to the full origin. IP addresses, HTTP and relying party IDs on a parent or sibling domain are refused. The local test binary has a separate localhost exception for an in-memory test authenticator.

## Sign in

1. Enter the instance address and choose **Dalej**. Select **Klucz dostępu** under the password form to sign in without a password, or choose **Użyj klucza dostępu** or the passkey under **Inne sposoby potwierdzenia** when the second step offers it.
2. Check the instance address in the box. In a narrow window choose **Dalsza część adresu** until you have seen all of it. On Windows choose **Użyj klucza** and complete the system prompt. On Linux, connect one FIDO2 security key. Enter its PIN in the masked field or leave it blank for a key with built-in user verification, then choose **Użyj klucza** and follow the device prompt. On macOS, plug in the key, enter its PIN or leave the field blank for a key that reads fingerprints, choose **Użyj klucza** and touch the key when it blinks. With several keys plugged in all of them blink first: touch the one you want, and only that one is given the PIN.
3. If you cancel or the prompt expires, try again. In the second step you can also choose another way. No password or alternate method is submitted automatically. An active device prompt may take time to close. On macOS Escape lets the key go at once. Repeated wrong PINs can lock a security key. On macOS a wrong PIN keeps the box open and says how many tries are left. When only one is left the app sends nothing at first: it says so, empties the field, and passes on only a PIN typed again after that.

## Add or remove a credential

When the server asks you to enroll, choose **Klucz dostępu**. Save any single-use recovery codes securely, tick **Kody są zapisane w bezpiecznym miejscu** and choose **Przejdź do Stellarr**. From a signed-in account open **Logowanie i bezpieczeństwo** in the settings and choose **Klucz dostępu**, then give the key an optional name. A recent sign-in, the password or a second step may be required first. The pane shows nothing of the account's security while you share your screen. Save new recovery codes the same way before choosing **Gotowe**.

The client requests a discoverable ES256 credential. A device without storage for discoverable credentials may refuse enrollment. To remove an existing method, check its name and dates, choose **Usuń**, then confirm. Removal ends other sessions and revokes remembered devices. Server policy can disallow removing the last method. The credential may still exist in the device’s storage. Manage that copy with the operating system or key vendor’s tools.

## Platform requirements and limits

- **Windows x64** requires 64-bit Windows 10 version 1903 or later, the first release with the [native WebAuthn API](https://learn.microsoft.com/en-us/windows/win32/api/webauthn/). The app imports `webauthn.dll` when it starts, so it does not start at all on older versions. Keep Stellarr in the foreground. Windows handles credential selection, Windows Hello and supported security key prompts.
- **Linux x64** requires [libfido2](https://developers.yubico.com/libfido2/Manuals/) 1.10 or later and permission to access the device. Ubuntu 22.04 users can install the runtime with `sudo apt-get install libfido2-1`. The client loads the system library on demand. A PIN is passed only to libfido2, never to the server. Linux requires exactly one attached key and a single matching account. If several credentials match, use password sign-in and the account-specific second step. Desktop password manager stores and QR-based phone handoff are unavailable in this Linux implementation.
- All three platforms require user presence and verification. The server checks the challenge, credential, signature and account. The application stores no credential private keys. System prompts may stay open after Escape. A completed enrollment request can already have changed server state. Check the account’s methods before retrying.
- **macOS** lends its own passkeys, Touch ID and iCloud, only to an app signed with an Apple certificate, which Stellarr does not have. The app speaks CTAP2 to a USB security key itself, with nothing to install and no permission to grant. On a Mac laptop macOS may first ask whether a new accessory may connect; allow it, or the key is not seen.
  - The key needs FIDO2 and a PIN or a fingerprint reader of its own. Set or change the PIN in the maker's program or in a browser's settings; the app does not do that. Keys that speak only U2F, NFC and Bluetooth do not work here.
  - A PIN goes to the key only, encrypted for it, never to the server. A key that holds several accounts of this instance does not say which one you mean, so use password sign-in and the account-specific second step.
  - A key that is already on the account is refused when it is added again.

## Verification

Run the following from `desktop/` with the API binary built and with the desktop development dependencies installed.

```sh
cargo test --locked -p stellarr-client --lib auth::passkey
cargo test --locked -p stellarr-demo --lib login::
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --lib passkey_loopback -- --ignored
# Linux only, with libfido2 installed: resolves its symbols without opening a
# device, then checks it and the app's own CTAP2 against the same key in memory
cargo test --locked -p stellarr-client --lib auth::passkey::linux -- --ignored
```

The loopback test uses a disposable Testing API and a whole security key in memory, spoken to over CTAP2 as macOS speaks to one in a USB port. It exercises enrollment, backup code acknowledgement, second-step verification, passwordless sign-in and removal. Other tests reject unsafe origins, missing user verification, mismatched relying party hashes and malformed answers of a key. These checks do not exercise physical security keys, the USB transport of any system, Windows Hello or an operating system credential store.
