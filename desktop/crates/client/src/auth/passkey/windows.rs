use super::*;
use windows_sys::Win32::{
    Networking::WindowsWebServices::*,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub(super) fn perform(mut options: Options) -> ResultWire<Value> {
    let rp = wide(&options.rp);
    let public = WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY;
    let mut list: Vec<_> = options
        .ids
        .iter_mut()
        .map(|id| WEBAUTHN_CREDENTIAL {
            dwVersion: 1,
            cbId: id.len() as u32,
            pbId: id.as_mut_ptr(),
            pwszCredentialType: public,
        })
        .collect();
    let credentials = WEBAUTHN_CREDENTIALS {
        cCredentials: list.len() as u32,
        pCredentials: if list.is_empty() {
            std::ptr::null_mut()
        } else {
            list.as_mut_ptr()
        },
    };
    let client = WEBAUTHN_CLIENT_DATA {
        dwVersion: 1,
        cbClientDataJSON: options.client.len() as u32,
        pbClientDataJSON: options.client.as_mut_ptr(),
        pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
    };
    let required = WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED;
    // SAFETY: all pointers refer to owned buffers kept alive during these
    // synchronous calls. Only read the version 1 prefix of DLL-owned records.
    unsafe {
        let window = GetForegroundWindow();
        let mut pid = 0;
        if window.is_null()
            || GetWindowThreadProcessId(window, &mut pid) == 0
            || pid != std::process::id()
        {
            return Err("Przywróć okno Stellarr i spróbuj ponownie.");
        }
        if let Some(user) = &mut options.user {
            let relying = WEBAUTHN_RP_ENTITY_INFORMATION {
                dwVersion: 1,
                pwszId: rp.as_ptr(),
                pwszName: rp.as_ptr(),
                ..Default::default()
            };
            let name = wide(&user.name);
            let display = wide(&user.display);
            let who = WEBAUTHN_USER_ENTITY_INFORMATION {
                dwVersion: 1,
                cbId: user.id.len() as u32,
                pbId: user.id.as_mut_ptr(),
                pwszName: name.as_ptr(),
                pwszDisplayName: display.as_ptr(),
                ..Default::default()
            };
            let mut algorithm = WEBAUTHN_COSE_CREDENTIAL_PARAMETER {
                dwVersion: 1,
                pwszCredentialType: public,
                lAlg: -7,
            };
            let params = WEBAUTHN_COSE_CREDENTIAL_PARAMETERS {
                cCredentialParameters: 1,
                pCredentialParameters: &mut algorithm,
            };
            let make = WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS {
                dwVersion: 1,
                dwTimeoutMilliseconds: options.timeout,
                CredentialList: credentials,
                bRequireResidentKey: 1,
                dwUserVerificationRequirement: required,
                dwAttestationConveyancePreference: WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE,
                ..Default::default()
            };
            let mut raw = std::ptr::null_mut();
            if WebAuthNAuthenticatorMakeCredential(
                window, &relying, &who, &params, &client, &make, &mut raw,
            ) != 0
                || raw.is_null()
            {
                return Err(REJECTED);
            }
            let result = (|| {
                options.response(
                    buffer((*raw).pbCredentialId, (*raw).cbCredentialId as usize)?,
                    buffer(
                        (*raw).pbAuthenticatorData,
                        (*raw).cbAuthenticatorData as usize,
                    )?,
                    &[],
                    &[],
                )
            })();
            WebAuthNFreeCredentialAttestation(raw);
            result
        } else {
            let get = WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS {
                dwVersion: 1,
                dwTimeoutMilliseconds: options.timeout,
                CredentialList: credentials,
                dwUserVerificationRequirement: required,
                ..Default::default()
            };
            let mut raw = std::ptr::null_mut();
            if WebAuthNAuthenticatorGetAssertion(window, rp.as_ptr(), &client, &get, &mut raw) != 0
                || raw.is_null()
            {
                return Err(REJECTED);
            }
            let result = (|| {
                options.response(
                    buffer((*raw).Credential.pbId, (*raw).Credential.cbId as usize)?,
                    buffer(
                        (*raw).pbAuthenticatorData,
                        (*raw).cbAuthenticatorData as usize,
                    )?,
                    buffer((*raw).pbSignature, (*raw).cbSignature as usize)?,
                    buffer((*raw).pbUserId, (*raw).cbUserId as usize)?,
                )
            })();
            WebAuthNFreeAssertion(raw);
            result
        }
    }
}
