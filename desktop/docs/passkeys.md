# Native passkeys on Windows and Linux

Use the instance’s public HTTPS origin, including its nonstandard port if any. The server must have that address configured for WebAuthn. The client checks that the relying party ID exactly matches the instance hostname and binds the signature to the full origin. IP addresses, HTTP and relying party IDs on a parent or sibling domain are refused. The local test binary has a separate localhost exception for an in-memory test authenticator.

## Sign in

1. Enter the instance address and choose **Dalej**. Select **Klucz dostępu** under the password form to sign in without a password, or choose **Użyj klucza dostępu** or the passkey under **Inne sposoby potwierdzenia** when the second step offers it.
2. Check the instance address in the box. In a narrow window choose **Dalsza część adresu** until you have seen all of it. On Windows choose **Użyj klucza** and complete the system prompt. On Linux, connect one FIDO2 security key. Enter its PIN in the masked field or leave it blank for a key with built-in user verification, then choose **Użyj klucza** and follow the device prompt.
3. If you cancel or the prompt expires, try again. In the second step you can also choose another way. No password or alternate method is submitted automatically. An active device prompt may take time to close. Repeated wrong PINs can lock a security key.

## Add or remove a credential

When the server asks you to enroll, choose **Klucz dostępu**. Save any single-use recovery codes securely, tick **Kody są zapisane w bezpiecznym miejscu** and choose **Przejdź do Stellarr**. From a signed-in account open **Logowanie i bezpieczeństwo** in the settings and choose **Klucz dostępu**, then give the key an optional name. A recent sign-in, the password or a second step may be required first. The pane shows nothing of the account's security while you share your screen. Save new recovery codes the same way before choosing **Gotowe**.

The client requests a discoverable ES256 credential. A device without storage for discoverable credentials may refuse enrollment. To remove an existing method, check its name and dates, choose **Usuń**, then confirm. Removal ends other sessions and revokes remembered devices. Server policy can disallow removing the last method. The credential may still exist in the device’s storage. Manage that copy with the operating system or key vendor’s tools.

## Platform requirements and limits

- **Windows x64** requires 64-bit Windows 10 version 1903 or later, the first release with the [native WebAuthn API](https://learn.microsoft.com/en-us/windows/win32/api/webauthn/). The app imports `webauthn.dll` when it starts, so it does not start at all on older versions. Keep Stellarr in the foreground. Windows handles credential selection, Windows Hello and supported security key prompts.
- **Linux x64** requires [libfido2](https://developers.yubico.com/libfido2/Manuals/) 1.10 or later and permission to access the device. Ubuntu 22.04 users can install the runtime with `sudo apt-get install libfido2-1`. The client loads the system library on demand. A PIN is passed only to libfido2, never to the server. Linux requires exactly one attached key and a single matching account. If several credentials match, use password sign-in and the account-specific second step. Desktop password manager stores and QR-based phone handoff are unavailable in this Linux implementation.
- Both platforms require user presence and verification. The server checks the challenge, credential, signature and account. The application stores no credential private keys. System prompts may stay open after Escape. A completed enrollment request can already have changed server state. Check the account’s methods before retrying.
- **macOS** gives passkeys only to an app signed with an Apple certificate, which Stellarr does not have. There the app offers none: sign in with the password and another second step.

## Verification

Run the following from `desktop/` with the API binary built and with the desktop development dependencies installed.

```sh
cargo test --locked -p stellarr-client --lib auth::passkey
cargo test --locked -p stellarr-demo --lib login::
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --lib passkey_loopback -- --ignored
# Linux only, resolves library symbols without opening a device
cargo test --locked -p stellarr-client --lib linux_passkey_symbols -- --ignored
```

The loopback test uses a disposable Testing API and an in-memory ES256 key. It exercises enrollment, backup code acknowledgement, second-step verification, passwordless sign-in and removal. Other tests reject unsafe origins, missing user verification and mismatched relying party hashes. These checks do not exercise physical security keys, Windows Hello or an operating system credential store.
