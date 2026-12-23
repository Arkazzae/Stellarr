//! The in-memory key and our own CTAP2 client against the system's libfido2,
//! whose authors know neither: it speaks to the key through given functions,
//! so no device is opened.
use super::{
    ctap::memory::{Key, Memory},
    *,
};
use ctap::Wire;
use std::{
    cell::RefCell,
    sync::Arc,
    time::{Duration, Instant},
};

#[repr(C)]
struct Io {
    open: unsafe extern "C" fn(Str) -> Obj,
    close: unsafe extern "C" fn(Obj),
    read: unsafe extern "C" fn(Obj, *mut u8, usize, c_int) -> c_int,
    write: unsafe extern "C" fn(Obj, Data, usize) -> c_int,
}
thread_local! {
    /// The key that is opened next.
    static NEXT: RefCell<Option<Memory>> = const { RefCell::new(None) };
}
unsafe extern "C" fn open(_: Str) -> Obj {
    let key = NEXT.take().expect("a key to open");
    Box::into_raw(Box::new(key)).cast()
}
unsafe extern "C" fn close(key: Obj) {
    // SAFETY: made by `open`, and closed once.
    drop(unsafe { Box::from_raw(key.cast::<Memory>()) });
}
unsafe extern "C" fn read(key: Obj, out: *mut u8, length: usize, ms: c_int) -> c_int {
    assert_eq!(length, 64);
    // SAFETY: made by `open` and not closed yet; libfido2 uses it from one
    // thread, and `out` holds `length` bytes.
    let (key, out) = unsafe {
        let out = std::slice::from_raw_parts_mut(out, length);
        (&mut *key.cast::<Memory>(), out)
    };
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(ms.try_into().unwrap_or(20_000)) {
        match key.take(Duration::from_millis(50)) {
            Ok(Some(report)) => {
                out.copy_from_slice(&report);
                return 64;
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    -1
}
unsafe extern "C" fn write(key: Obj, data: Data, length: usize) -> c_int {
    // SAFETY: as in `read`.
    let (key, data) = unsafe {
        let data = std::slice::from_raw_parts(data, length);
        (&mut *key.cast::<Memory>(), data)
    };
    // The report's number comes first, as hidraw wants it.
    let Some((0, report)) = data.split_first().map(|(number, rest)| (*number, rest)) else {
        return -1;
    };
    match key.send(report.try_into().expect("a report of 64 bytes")) {
        Ok(()) => length as c_int,
        Err(_) => -1,
    }
}

fn theirs(f: &Fido, key: &Memory, options: &Options, pin: &str) -> ResultWire<Value> {
    loop {
        let (heard, astray) = {
            let key = key.key();
            (key.heard.len(), key.astray)
        };
        let answer = once(f, key, options, pin);
        let mut key = key.key();
        if key.astray == astray {
            return answer;
        }
        // Before 1.11 libfido2 drops the zero that one in 128 of its points
        // has at the front of a half. A key turns such a point away before it
        // looks at the PIN, so it is as if nothing was said.
        key.heard.truncate(heard);
    }
}
fn once(f: &Fido, key: &Memory, options: &Options, pin: &str) -> ResultWire<Value> {
    const IO: Io = Io {
        open,
        close,
        read,
        write,
    };
    let pin = CString::new(pin).unwrap();
    NEXT.set(Some(key.clone()));
    // SAFETY: as in `perform`, with a device made from the functions above.
    unsafe {
        let library = &f._library;
        let new = library.get::<unsafe extern "C" fn() -> Obj>(b"fido_dev_new\0");
        let set = library
            .get::<unsafe extern "C" fn(Obj, *const Io) -> c_int>(b"fido_dev_set_io_functions\0");
        let open = library.get::<unsafe extern "C" fn(Obj, Str) -> c_int>(b"fido_dev_open\0");
        (f.init)(2);
        let mut dev = new.unwrap()();
        assert_eq!(set.unwrap()(dev, &IO), 0);
        assert_eq!((f.dev_set_timeout)(dev, 20_000), 0);
        assert_eq!(open.unwrap()(dev, c"memory".as_ptr()), 0);
        let answer = if options.user.is_some() {
            let mut item = (f.cred_new)();
            let answer = exchange(f, dev, item, pin.as_ptr(), options);
            (f.cred_free)(&mut item);
            answer
        } else {
            let mut item = (f.assert_new)();
            let answer = exchange(f, dev, item, pin.as_ptr(), options);
            (f.assert_free)(&mut item);
            answer
        };
        (f.dev_close)(dev);
        (f.dev_free)(&mut dev);
        answer
    }
}
fn ours(key: &Memory, options: &Options, pin: &str) -> ResultWire<Value> {
    let watch = ctap::Watch {
        stop: Arc::default(),
        until: Instant::now() + Duration::from_secs(20),
    };
    let wire = Box::new(key.clone());
    let pin = Secret::new(pin.into());
    ctap::run(vec![wire], options, &pin, None, &watch).map_err(ctap::Fail::say)
}
fn options(make: bool, ids: &[Vec<u8>]) -> Options {
    Options {
        rp: "chat.example".into(),
        client: b"made up".to_vec(),
        ids: ids.to_vec(),
        user: make.then(|| User {
            id: vec![7; 16],
            name: "maja".into(),
            display: "Maja Żółw".into(),
        }),
        timeout: 20_000,
    }
}

#[test]
#[ignore = "requires system libfido2.so.1, never opens a device"]
fn libfido2_and_our_client_agree_on_every_word() {
    let f = Fido::load().expect("resolve all required libfido2 symbols");
    let theirs: &dyn Fn(&Memory, &Options, &str) -> _ =
        &|key, options, pin| theirs(&f, key, options, pin);
    for protocol in [1, 2] {
        for tokens in [true, false] {
            let new = || {
                Memory::new(Key {
                    protocols: vec![protocol],
                    tokens,
                    ..Key::new()
                })
            };
            let absent = [vec![1; 48], vec![2; 48]];
            // Each makes a credential, and both sign in with it, by its name
            // and without: what one side writes the other reads.
            let said = [theirs, &ours].map(|make| {
                let key = new();
                make(&key, &options(true, &absent), "2580").unwrap();
                let ids = key.key().ids();
                for sign in [theirs, &ours] {
                    for list in [&[][..], &ids, &[&absent[..], &ids].concat()] {
                        let options = options(false, list);
                        let answer = sign(&key, &options, "2580").unwrap();
                        assert!(key.key().signed(&options, &answer));
                    }
                }
                // Neither takes a second try by itself.
                assert!(make(&key, &options(false, &[]), "1111").is_err());
                assert_eq!(key.key().tries, 7);
                assert!(make(&key, &options(true, &ids), "2580").is_err());
                assert_eq!(key.key().ids().len(), 1);

                // The same requests, but for what is new each time.
                let same = new();
                make(&same, &options(true, &[]), "2580").unwrap();
                make(&same, &options(false, &absent), "2580").unwrap_err();
                make(&same, &options(false, &[]), "2580").unwrap();
                same.key().plain()
            });
            assert_eq!(said[0], said[1], "protocol {protocol}, tokens {tokens}");
        }
    }
}
