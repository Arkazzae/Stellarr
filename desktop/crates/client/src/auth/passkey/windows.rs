use super::*;
use windows_sys::{
    Win32::{
        Networking::WindowsWebServices::*,
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
    core::HRESULT,
};
#[cfg(test)]
mod tests;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// A record the system answered with. Its memory is the system's, and is
/// given back when this is dropped, however the reading ended.
///
/// Fields are read through the pointer, never through a reference to the
/// whole record: an older system's record is shorter than the type here.
/// Those read are of version 1, which every system has.
struct Record<T> {
    raw: *mut T,
    free: unsafe extern "system" fn(*const T),
}
impl<T> Record<T> {
    /// What a call that ended with `code` put in `raw`, if it went well.
    ///
    /// # Safety
    /// After a `code` of 0, `raw` is null or a record as webauthn.h has it,
    /// which nobody else frees and `free` is for.
    unsafe fn new(
        code: HRESULT,
        raw: *mut T,
        free: unsafe extern "system" fn(*const T),
    ) -> ResultWire<Self> {
        if code != 0 || raw.is_null() {
            return Err(CLOSED);
        }
        Ok(Self { raw, free })
    }
}
impl<T> Drop for Record<T> {
    fn drop(&mut self) {
        // SAFETY: the record is ours to free, see `new`, and nothing read
        // from it outlives this.
        unsafe { (self.free)(self.raw) }
    }
}
impl Record<WEBAUTHN_CREDENTIAL_ATTESTATION> {
    fn response(&self, options: &Options) -> ResultWire<Value> {
        let raw = self.raw;
        // SAFETY: not null and alive as long as `self`, see `new`. `buffer`
        // takes a null pointer only with no length.
        unsafe {
            options.response(
                buffer((*raw).pbCredentialId, (*raw).cbCredentialId as usize)?,
                buffer(
                    (*raw).pbAuthenticatorData,
                    (*raw).cbAuthenticatorData as usize,
                )?,
                &[],
                &[],
            )
        }
    }
}
impl Record<WEBAUTHN_ASSERTION> {
    fn response(&self, options: &Options) -> ResultWire<Value> {
        let raw = self.raw;
        // SAFETY: as above. A key that was asked for by its id may name no
        // user: null, with no length.
        unsafe {
            options.response(
                buffer((*raw).Credential.pbId, (*raw).Credential.cbId as usize)?,
                buffer(
                    (*raw).pbAuthenticatorData,
                    (*raw).cbAuthenticatorData as usize,
                )?,
                buffer((*raw).pbSignature, (*raw).cbSignature as usize)?,
                buffer((*raw).pbUserId, (*raw).cbUserId as usize)?,
            )
        }
    }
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
    // synchronous calls, and each answer goes with the function that frees it.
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
            let code = WebAuthNAuthenticatorMakeCredential(
                window, &relying, &who, &params, &client, &make, &mut raw,
            );
            let made = Record::new(code, raw, WebAuthNFreeCredentialAttestation)?;
            made.response(&options)
        } else {
            let get = WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS {
                dwVersion: 1,
                dwTimeoutMilliseconds: options.timeout,
                CredentialList: credentials,
                dwUserVerificationRequirement: required,
                ..Default::default()
            };
            let mut raw = std::ptr::null_mut();
            let code =
                WebAuthNAuthenticatorGetAssertion(window, rp.as_ptr(), &client, &get, &mut raw);
            Record::new(code, raw, WebAuthNFreeAssertion)?.response(&options)
        }
    }
}
