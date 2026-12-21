//! The wrapping key under DPAPI for the current Windows user, in a file
//! beside the sealed keys. Other accounts and other machines cannot open it.
use super::{Bytes, Fault, Keystore, Pending, read_limited, remove, store_file};
use std::path::PathBuf;
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

pub(super) struct Dpapi(pub(super) PathBuf);

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    }
}

fn take(out: CRYPT_INTEGER_BLOB) -> Option<Bytes> {
    if out.pbData.is_null() {
        return None;
    }
    // SAFETY: DPAPI returned cbData bytes at pbData, allocated by LocalAlloc.
    let bytes = unsafe { std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize) };
    let copy = Zeroizing::new(bytes.to_vec());
    bytes.zeroize();
    // SAFETY: frees the DPAPI output buffer exactly once.
    unsafe { LocalFree(out.pbData.cast()) };
    Some(copy)
}

fn protect(secret: &[u8], entropy: &[u8]) -> Option<Bytes> {
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: input blobs borrow live slices for the call, out is writable.
    let ok = unsafe {
        CryptProtectData(
            &blob(secret),
            std::ptr::null(),
            &blob(entropy),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 { None } else { take(out) }
}

fn unprotect(sealed: &[u8], entropy: &[u8]) -> Option<Bytes> {
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: input blobs borrow live slices for the call, out is writable.
    let ok = unsafe {
        CryptUnprotectData(
            &blob(sealed),
            std::ptr::null_mut(),
            &blob(entropy),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 { None } else { take(out) }
}

impl Dpapi {
    fn path(&self, item: &str) -> PathBuf {
        self.0.join(format!("{item}.dpapi"))
    }
}

impl Keystore for Dpapi {
    fn load<'a>(&'a self, item: &'a str) -> Pending<'a, Option<Bytes>> {
        let path = self.path(item);
        let entropy = item.as_bytes().to_vec();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                if path.symlink_metadata().is_err() {
                    return Ok(None);
                }
                let sealed = read_limited(&path, 4096).ok_or(Fault::Failed)?;
                unprotect(&sealed, &entropy).map(Some).ok_or(Fault::Failed)
            })
            .await
            .map_err(|_| Fault::Failed)?
        })
    }

    fn save<'a>(&'a self, item: &'a str, secret: &'a [u8]) -> Pending<'a, ()> {
        let path = self.path(item);
        let entropy = item.as_bytes().to_vec();
        let secret = Zeroizing::new(secret.to_vec());
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let sealed = protect(&secret, &entropy).ok_or(Fault::Failed)?;
                store_file(&path, &sealed).map_err(|_| Fault::Failed)
            })
            .await
            .map_err(|_| Fault::Failed)?
        })
    }

    fn delete<'a>(&'a self, item: &'a str) -> Pending<'a, ()> {
        let path = self.path(item);
        Box::pin(async move {
            remove(&path);
            Ok(())
        })
    }
}
