use super::*;
use std::cell::Cell;
use std::ptr::null_mut;

const SITE: &str = "chat.example";
const ID: [u8; 2] = [3, 4];

thread_local! {
    static FREED: Cell<usize> = const { Cell::new(0) };
}
unsafe extern "system" fn free<T>(_: *const T) {
    FREED.set(FREED.get() + 1);
}

fn options(user: Option<User>, ids: Vec<Vec<u8>>) -> Options {
    Options {
        rp: SITE.into(),
        client: b"{}".to_vec(),
        ids,
        user,
        timeout: 1000,
    }
}
fn len(bytes: &[u8]) -> u32 {
    bytes.len() as u32
}
/// What an authenticator says of the site: touched and verified, and more.
fn said_of_site(flags: u8) -> Vec<u8> {
    let mut auth = digest(&SHA256, SITE.as_bytes()).as_ref().to_vec();
    auth.extend_from_slice(&[flags, 0, 0, 0, 1]);
    auth
}

#[test]
fn an_answer_that_did_not_come_is_not_read_or_freed() {
    FREED.set(0);
    let mut there = WEBAUTHN_ASSERTION::default();
    for (code, raw) in [(0, null_mut()), (-1, null_mut()), (-1, &raw mut there)] {
        // SAFETY: only a code of 0 says that there is a record.
        let record = unsafe { Record::new(code, raw, free) };
        assert_eq!(record.err(), Some(CLOSED));
    }
    assert_eq!(FREED.get(), 0);
}

#[test]
fn a_sign_in_is_read_and_freed_once() {
    let (mut id, mut auth, mut signature) = (ID, said_of_site(5), [9; 70]);
    let mut answer = WEBAUTHN_ASSERTION {
        dwVersion: 1,
        cbAuthenticatorData: len(&auth),
        pbAuthenticatorData: auth.as_mut_ptr(),
        cbSignature: len(&signature),
        pbSignature: signature.as_mut_ptr(),
        ..Default::default()
    };
    answer.Credential.cbId = len(&id);
    answer.Credential.pbId = id.as_mut_ptr();
    let options = options(None, vec![ID.to_vec()]);
    let read = |answer: &mut WEBAUTHN_ASSERTION| {
        FREED.set(0);
        // SAFETY: a record of the test's own, which outlives the call.
        let record = unsafe { Record::new(0, answer, free) }.unwrap();
        let response = record.response(&options);
        assert_eq!(FREED.get(), 0);
        drop(record);
        assert_eq!(FREED.get(), 1);
        response
    };
    // A key asked for by its id may name no user.
    let response = read(&mut answer).unwrap();
    assert_eq!(response["id"], B64.encode(&ID));
    assert_eq!(response["response"]["signature"], B64.encode(&signature));
    assert_eq!(response["response"]["userHandle"], Value::Null);
    // A length with nothing behind it is refused, and freed all the same.
    answer.cbUserId = 8;
    assert_eq!(read(&mut answer), Err(REJECTED));
    answer.cbUserId = 0;
    answer.pbSignature = null_mut();
    assert_eq!(read(&mut answer), Err(REJECTED));
    answer.cbSignature = 0;
    assert_eq!(read(&mut answer), Err(REJECTED));
}

#[test]
fn a_new_key_is_read_and_freed_once() {
    let mut auth = said_of_site(0x45);
    auth.extend_from_slice(&[7; 16]);
    auth.extend_from_slice(&[0, 2, 3, 4, 0xa0]);
    let mut id = ID;
    let mut made = WEBAUTHN_CREDENTIAL_ATTESTATION {
        dwVersion: 1,
        cbAuthenticatorData: len(&auth),
        pbAuthenticatorData: auth.as_mut_ptr(),
        cbCredentialId: len(&id),
        pbCredentialId: id.as_mut_ptr(),
        ..Default::default()
    };
    let user = User {
        id: vec![1],
        name: "ada".into(),
        display: "Ada".into(),
    };
    let options = options(Some(user), Vec::new());
    let read = |made: &mut WEBAUTHN_CREDENTIAL_ATTESTATION| {
        FREED.set(0);
        // SAFETY: a record of the test's own, which outlives the call.
        let response = unsafe { Record::new(0, made, free) }
            .unwrap()
            .response(&options);
        assert_eq!(FREED.get(), 1);
        response
    };
    let response = read(&mut made).unwrap();
    assert_eq!(response["id"], B64.encode(&ID));
    assert!(response["response"]["attestationObject"].is_string());
    made.pbAuthenticatorData = null_mut();
    assert_eq!(read(&mut made), Err(REJECTED));
}
