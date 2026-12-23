//! libfido2.so.1, loaded on demand from system library directories only.
use super::*;
use libloading::Library;
use std::ffi::{CString, c_char, c_int, c_void};
use std::ptr::null;

const LIB: &str = "Zainstaluj bibliotekę libfido2 (1.10 lub nowszą).";
const DEVICE: &str = "Podłącz jeden klucz FIDO2 i sprawdź dostęp do USB.";
type Obj = *mut c_void;
type Str = *const c_char;
type Data = *const u8;

macro_rules! bindings {
    ($($name:ident ($($ty:ty),*) -> $ret:ty;)*)=>{
        struct Fido{
            $($name:unsafe extern "C" fn($($ty),*)->$ret,)*
            _library:Library,
        }
        impl Fido {
            fn load()->ResultWire<Self>{
                // SAFETY: libfido2's stable C ABI. Resolve every required
                // symbol before opening a device. Library owns the functions.
                unsafe {
                    let library=["/usr/lib/x86_64-linux-gnu/libfido2.so.1","/usr/lib64/libfido2.so.1","/usr/lib/libfido2.so.1"]
                        .iter().find_map(|path|Library::new(path).ok()).ok_or(LIB)?;
                    Ok(Self{
                        $($name:*library.get(concat!("fido_",stringify!($name),"\0").as_bytes()).map_err(|_|LIB)?,)*
                        _library:library,
                    })
                }
            }
        }
    }
}
bindings! {
    init(c_int)->();
    dev_info_new(usize)->Obj;
    dev_info_manifest(Obj,usize,*mut usize)->c_int;
    dev_info_ptr(Obj,usize)->Obj;
    dev_info_free(*mut Obj,usize)->();
    dev_new_with_info(Obj)->Obj;
    dev_set_timeout(Obj,c_int)->c_int;
    dev_open_with_info(Obj)->c_int;
    dev_close(Obj)->c_int;
    dev_free(*mut Obj)->();
    cred_new()->Obj;
    cred_free(*mut Obj)->();
    cred_set_rp(Obj,Str,Str)->c_int;
    cred_set_user(Obj,Data,usize,Str,Str,Str)->c_int;
    cred_set_type(Obj,c_int)->c_int;
    cred_set_rk(Obj,c_int)->c_int;
    cred_set_uv(Obj,c_int)->c_int;
    cred_set_clientdata_hash(Obj,Data,usize)->c_int;
    cred_exclude(Obj,Data,usize)->c_int;
    dev_make_cred(Obj,Obj,Str)->c_int;
    cred_id_ptr(Obj)->Data;
    cred_id_len(Obj)->usize;
    cred_authdata_raw_ptr(Obj)->Data;
    cred_authdata_raw_len(Obj)->usize;
    assert_new()->Obj;
    assert_free(*mut Obj)->();
    assert_set_rp(Obj,Str)->c_int;
    assert_set_clientdata_hash(Obj,Data,usize)->c_int;
    assert_set_uv(Obj,c_int)->c_int;
    assert_set_up(Obj,c_int)->c_int;
    assert_allow_cred(Obj,Data,usize)->c_int;
    dev_get_assert(Obj,Obj,Str)->c_int;
    assert_count(Obj)->usize;
    assert_id_ptr(Obj,usize)->Data;
    assert_id_len(Obj,usize)->usize;
    assert_authdata_ptr(Obj,usize)->Data;
    assert_authdata_len(Obj,usize)->usize;
    assert_sig_ptr(Obj,usize)->Data;
    assert_sig_len(Obj,usize)->usize;
    assert_user_id_ptr(Obj,usize)->Data;
    assert_user_id_len(Obj,usize)->usize;
}

fn ok(status: c_int) -> ResultWire<()> {
    match status {
        0 => Ok(()),
        0x31 => Err("Błędny PIN klucza. Kolejne błędy mogą zablokować klucz."),
        0x32 | 0x34 => Err("PIN klucza jest zablokowany."),
        0x36 => Err("Wymagany PIN klucza FIDO2."),
        _ => Err(CLOSED),
    }
}
const TRUE: c_int = 2;

pub(super) fn perform(options: Options, pin: Secret) -> ResultWire<Value> {
    let f = Fido::load()?;
    let pin = pin.reveal();
    if pin.len() > 63 || pin.as_bytes().contains(&0) {
        return Err(INVALID);
    }
    let mut secret = zeroize::Zeroizing::new([0u8; 64]);
    secret[..pin.len()].copy_from_slice(pin.as_bytes());
    let pin = if pin.is_empty() {
        null()
    } else {
        secret.as_ptr().cast::<c_char>()
    };
    // SAFETY: each handle is non-null, created and released by the same
    // library. Keep the device list alive through close. Never retry a PIN.
    unsafe {
        (f.init)(2); // FIDO_DISABLE_U2F_FALLBACK
        let mut infos = (f.dev_info_new)(2);
        if infos.is_null() {
            return Err(DEVICE);
        }
        let mut count = 0;
        let mut dev = std::ptr::null_mut();
        if (f.dev_info_manifest)(infos, 2, &mut count) == 0 && count == 1 {
            let info = (f.dev_info_ptr)(infos, 0);
            if !info.is_null() {
                dev = (f.dev_new_with_info)(info);
            }
        }
        let result = if dev.is_null()
            || (f.dev_set_timeout)(dev, options.timeout as i32) != 0
            || (f.dev_open_with_info)(dev) != 0
        {
            Err(DEVICE)
        } else {
            let make = options.user.is_some();
            let mut item = if make {
                (f.cred_new)()
            } else {
                (f.assert_new)()
            };
            let result = if item.is_null() {
                Err(DEVICE)
            } else {
                let result = exchange(&f, dev, item, pin, &options);
                if make {
                    (f.cred_free)(&mut item)
                } else {
                    (f.assert_free)(&mut item)
                }
                result
            };
            (f.dev_close)(dev);
            result
        };
        if !dev.is_null() {
            (f.dev_free)(&mut dev)
        }
        (f.dev_info_free)(&mut infos, 2);
        result
    }
}

unsafe fn exchange(
    f: &Fido,
    dev: Obj,
    item: Obj,
    pin: Str,
    options: &Options,
) -> ResultWire<Value> {
    let rp = CString::new(options.rp.as_str()).map_err(|_| INVALID)?;
    let hash = digest(&SHA256, &options.client);
    // SAFETY: perform owns dev and item, and all input buffers and PIN live
    // through the synchronous request. Response slices are copied before free.
    unsafe {
        if let Some(user) = &options.user {
            let name = CString::new(user.name.as_str()).map_err(|_| INVALID)?;
            let display = CString::new(user.display.as_str()).map_err(|_| INVALID)?;
            ok((f.cred_set_type)(item, -7))?;
            ok((f.cred_set_rp)(item, rp.as_ptr(), rp.as_ptr()))?;
            ok((f.cred_set_user)(
                item,
                user.id.as_ptr(),
                user.id.len(),
                name.as_ptr(),
                display.as_ptr(),
                null(),
            ))?;
            ok((f.cred_set_clientdata_hash)(
                item,
                hash.as_ref().as_ptr(),
                32,
            ))?;
            ok((f.cred_set_rk)(item, TRUE))?;
            if pin.is_null() {
                ok((f.cred_set_uv)(item, TRUE))?
            }
            for id in &options.ids {
                ok((f.cred_exclude)(item, id.as_ptr(), id.len()))?
            }
            ok((f.dev_make_cred)(dev, item, pin))?;
            options.response(
                buffer((f.cred_id_ptr)(item), (f.cred_id_len)(item))?,
                buffer(
                    (f.cred_authdata_raw_ptr)(item),
                    (f.cred_authdata_raw_len)(item),
                )?,
                &[],
                &[],
            )
        } else {
            ok((f.assert_set_rp)(item, rp.as_ptr()))?;
            ok((f.assert_set_clientdata_hash)(
                item,
                hash.as_ref().as_ptr(),
                32,
            ))?;
            ok((f.assert_set_up)(item, TRUE))?;
            if pin.is_null() {
                ok((f.assert_set_uv)(item, TRUE))?
            }
            for id in &options.ids {
                ok((f.assert_allow_cred)(item, id.as_ptr(), id.len()))?
            }
            ok((f.dev_get_assert)(dev, item, pin))?;
            if (f.assert_count)(item) != 1 {
                return Err("Wybierz konto przez logowanie hasłem i użyj klucza w drugim kroku.");
            }
            options.response(
                buffer((f.assert_id_ptr)(item, 0), (f.assert_id_len)(item, 0))?,
                auth_bytes(buffer(
                    (f.assert_authdata_ptr)(item, 0),
                    (f.assert_authdata_len)(item, 0),
                )?)?,
                buffer((f.assert_sig_ptr)(item, 0), (f.assert_sig_len)(item, 0))?,
                buffer(
                    (f.assert_user_id_ptr)(item, 0),
                    (f.assert_user_id_len)(item, 0),
                )?,
            )
        }
    }
}

// libfido2 1.10 exposes assertion authData as a serialized CBOR byte
// string. Accept one definite, minimally encoded item and no trailing data.
fn auth_bytes(bytes: &[u8]) -> ResultWire<&[u8]> {
    let (len, data) = match bytes {
        [0x58, n, data @ ..] if *n >= 37 => (*n as usize, data),
        [0x59, hi, lo, data @ ..] if *hi != 0 => (u16::from_be_bytes([*hi, *lo]) as usize, data),
        _ => return Err(REJECTED),
    };
    (len == data.len()).then_some(data).ok_or(REJECTED)
}
#[cfg(test)]
mod check;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires system libfido2.so.1, never opens a device"]
    fn linux_passkey_symbols() {
        Fido::load().expect("resolve all required libfido2 symbols");
    }
    #[test]
    fn only_a_single_definite_cbor_byte_string_is_accepted() {
        let mut valid = vec![0x58, 37];
        valid.extend([0; 37]);
        assert_eq!(auth_bytes(&valid).unwrap().len(), 37);
        valid.push(0);
        assert!(auth_bytes(&valid).is_err());
        for malformed in [
            vec![0x58, 37],
            vec![0x59, 0, 37],
            vec![0x5f, 0xff],
            vec![0x78, 37],
        ] {
            assert!(auth_bytes(&malformed).is_err());
        }
    }
}
