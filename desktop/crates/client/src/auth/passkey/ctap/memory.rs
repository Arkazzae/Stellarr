//! A FIDO2 key that is not there: CTAP 2.0 or 2.1 over reports of 64 bytes,
//! for tests. It keeps to the rules a real key does and notes what it hears.
use super::*;
use ring::{
    rand::SystemRandom,
    signature::{
        ECDSA_P256_SHA256_ASN1, ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair,
        UnparsedPublicKey,
    },
};
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
};

const SHARED: [u8; 4] = [0xff; 4];
const NUMBER: [u8; 4] = [0, 0, 0, 7];

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Touch {
    /// After so many words that it waits for one.
    After(u32),
    Never,
}
/// Changes the reports of an answer on their way out.
type Bend = Box<dyn FnMut(&mut Vec<[u8; 64]>) + Send>;
/// Changes an answer to a command, status and all.
type Twist = Box<dyn FnMut(u8, &mut Vec<u8>) + Send>;

pub(crate) struct Passkey {
    id: Vec<u8>,
    rp: String,
    user: Vec<u8>,
    pair: EcdsaKeyPair,
    /// Not spoken of until its owner is known (credProtect at its strictest).
    hidden: bool,
}
pub(crate) struct Key {
    pub(crate) number: u64,
    pub(crate) versions: Vec<&'static str>,
    pub(crate) keeps: bool,
    /// Whether it can have a PIN, and the one it has.
    pub(crate) pins: bool,
    pub(crate) pin: &'static str,
    pub(crate) tries: u64,
    pub(crate) row: u32,
    pub(crate) change: bool,
    pub(crate) least: Option<i16>,
    /// A reader, and what it says of the finger.
    pub(crate) reader: Option<u8>,
    pub(crate) tokens: bool,
    pub(crate) protocols: Vec<i16>,
    pub(crate) count: Option<i16>,
    pub(crate) name: Option<i16>,
    pub(crate) message: Option<i16>,
    /// How long the names of its credentials are.
    pub(crate) names: usize,
    pub(crate) room: usize,
    pub(crate) hides: bool,
    /// Leaves out the name of the one credential it was asked for.
    pub(crate) short: bool,
    pub(crate) touch: Touch,
    pub(crate) speaks: bool,
    pub(crate) gone: bool,
    /// How many requests it turns away first, and with which reason.
    pub(crate) away: (u32, u8),
    pub(crate) bend: Option<Bend>,
    pub(crate) twist: Option<Twist>,
    pub(crate) heard: Vec<Vec<u8>>,
    pub(crate) cancelled: u32,
    /// How many points on no curve it was sent.
    pub(crate) astray: u32,
    pub(crate) passkeys: Vec<Passkey>,
    pub(crate) signed: u32,
    pub(crate) own: PrivateKey,
    pub(crate) token: Vec<u8>,
    /// What the token is good for, and where.
    pub(crate) uses: u64,
    pub(crate) site: String,
    pub(crate) out: VecDeque<[u8; 64]>,
    /// The request so far, and how long it will be.
    pub(crate) request: Vec<u8>,
    pub(crate) length: usize,
    pub(crate) waits: Option<u32>,
}
impl Key {
    /// A key of the kind sold now, with the PIN 2580.
    pub(crate) fn new() -> Self {
        Self {
            number: 1,
            versions: vec!["U2F_V2", "FIDO_2_0", "FIDO_2_1"],
            keeps: true,
            pins: true,
            pin: "2580",
            tries: 8,
            row: 0,
            change: false,
            least: None,
            reader: None,
            tokens: true,
            protocols: vec![2, 1],
            count: Some(8),
            name: Some(128),
            message: Some(1200),
            names: 48,
            room: 25,
            hides: false,
            short: false,
            touch: Touch::After(2),
            speaks: true,
            gone: false,
            away: (0, 0),
            bend: None,
            twist: None,
            heard: Vec::new(),
            cancelled: 0,
            astray: 0,
            passkeys: Vec::new(),
            signed: 0,
            own: PrivateKey::generate(&ECDH_P256).unwrap(),
            token: Vec::new(),
            uses: 0,
            site: String::new(),
            out: VecDeque::new(),
            request: Vec::new(),
            length: 0,
            waits: None,
        }
    }
    /// A key from before CTAP 2.1.
    pub(crate) fn older() -> Self {
        Self {
            versions: vec!["U2F_V2", "FIDO_2_0"],
            tokens: false,
            protocols: vec![1],
            count: None,
            name: None,
            message: None,
            ..Self::new()
        }
    }
    /// How often it was asked for something.
    pub(crate) fn asked(&self, command: u8) -> usize {
        self.heard.iter().filter(|r| r[0] == command).count()
    }
    /// Which tasks of its PIN it was asked for.
    pub(crate) fn tasks(&self) -> Vec<u64> {
        let asked = self.heard.iter().filter(|r| r[0] == 6);
        asked
            .map(|r| item(&r[1..]).unwrap().at(2).unwrap().number().unwrap())
            .collect()
    }
    pub(crate) fn ids(&self) -> Vec<Vec<u8>> {
        self.passkeys.iter().map(|p| p.id.clone()).collect()
    }

    /// The answer is signed by its last credential, for that one's owner.
    pub(in super::super) fn signed(&self, options: &Options, answer: &Value) -> bool {
        let read = |name| {
            let text = answer["response"][name].as_str().unwrap();
            B64.decode(text.as_bytes()).unwrap()
        };
        let mut message = read("authenticatorData");
        message.extend(digest(&SHA256, &options.client).as_ref());
        let passkey = self.passkeys.last().unwrap();
        let public = passkey.pair.public_key().as_ref();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, public)
            .verify(&message, &read("signature"))
            .is_ok()
            && read("userHandle") == passkey.user
    }
    /// What it heard, with zeros for what is new each time: keys, proofs and
    /// the hash of a PIN. The question of how many tries are left is not in.
    #[cfg(target_os = "linux")]
    pub(crate) fn plain(&self) -> Vec<Vec<u8>> {
        let asked = self.heard.iter().filter(|request| {
            let body = item(&request[1..]).ok();
            request[0] != 6 || body.and_then(|b| b.at(2)?.number()) != Some(1)
        });
        let plain = asked.map(|request| {
            let mut plain = request.clone();
            let Ok(body) = item(&request[1..]) else {
                return plain;
            };
            let new = match request[0] {
                1 => [body.at(8), None, None],
                2 => [body.at(6), None, None],
                _ => {
                    let point = body.at(3);
                    let half = |name| point.and_then(|point| point.at(name));
                    [half(-2), half(-3), body.at(6)]
                }
            };
            for part in new.into_iter().flatten().filter_map(Item::bytes) {
                let start = part.as_ptr() as usize - request.as_ptr() as usize;
                plain[start..start + part.len()].fill(0);
            }
            plain
        });
        plain.collect()
    }

    fn say(&mut self, channel: [u8; 4], command: u8, message: &[u8]) {
        let (first, rest) = message.split_at(message.len().min(57));
        let mut reports = vec![[0; 64]];
        reports[0][..4].copy_from_slice(&channel);
        reports[0][4] = 0x80 | command;
        reports[0][5..7].copy_from_slice(&(message.len() as u16).to_be_bytes());
        reports[0][7..7 + first.len()].copy_from_slice(first);
        for (number, part) in rest.chunks(59).enumerate() {
            let mut report = [0; 64];
            report[..4].copy_from_slice(&channel);
            report[4] = number as u8;
            report[5..5 + part.len()].copy_from_slice(part);
            reports.push(report);
        }
        if let Some(bend) = &mut self.bend {
            bend(&mut reports);
        }
        self.out.extend(reports);
    }
    fn answer(&mut self, mut answer: Vec<u8>) {
        self.waits = None;
        if let Some(twist) = &mut self.twist {
            twist(self.request[0], &mut answer);
        }
        self.say(NUMBER, 0x10, &answer);
    }
    fn hear(&mut self, report: &[u8; 64]) {
        let channel: [u8; 4] = report[..4].try_into().unwrap();
        if report[4] & 0x80 == 0 {
            assert_eq!(channel, NUMBER);
            assert!(self.request.len() < self.length);
            assert_eq!(usize::from(report[4]), (self.request.len() - 57) / 59);
            self.request.extend_from_slice(&report[5..]);
        } else {
            let length = usize::from(u16::from_be_bytes([report[5], report[6]]));
            match report[4] & 0x7f {
                0x06 => {
                    assert_eq!((channel, length), (SHARED, 8));
                    // CTAPHID 2, with CBOR and without U2F.
                    let end = [2, 5, 4, 3, if self.speaks { 0x0c } else { 0 }];
                    let answer = [&report[7..15], &NUMBER, &end].concat();
                    return self.say(SHARED, 0x06, &answer);
                }
                0x11 => {
                    assert_eq!((channel, length), (NUMBER, 0));
                    self.cancelled += 1;
                    if self.waits.is_some() {
                        self.answer(vec![0x2d]);
                    }
                    return;
                }
                command => assert_eq!((channel, command), (NUMBER, 0x10)),
            }
            assert!(self.waits.is_none(), "a request on top of another");
            self.length = length;
            self.request = report[7..].to_vec();
        }
        if self.request.len() < self.length {
            return;
        }
        self.request.truncate(self.length);
        if self.away.0 > 0 {
            self.away.0 -= 1;
            return self.say(NUMBER, 0x3f, &[self.away.1]);
        }
        let request = self.request.clone();
        self.heard.push(request);
        self.act(false);
    }
    /// Carries the request out, or refuses it. What needs a touch first says
    /// 0, and is carried out again once touched.
    fn act(&mut self, touched: bool) {
        let request = self.request.clone();
        let done = match (request[0], &request[1..]) {
            (4, []) => Ok(self.info()),
            (11, []) if touched => Ok(Vec::new()),
            (11, []) => Err(0),
            (6, body) => self.pin(item(body).unwrap(), touched),
            (1, body) => self.make(item(body).unwrap(), touched),
            (2, body) => self.assert(item(body).unwrap(), touched),
            _ => Err(1),
        };
        match done {
            Ok(body) => self.answer([&[0][..], &body].concat()),
            Err(0) => {
                self.waits = Some(match self.touch {
                    Touch::After(words) => words,
                    Touch::Never => u32::MAX,
                });
            }
            Err(status) => self.answer(vec![status]),
        }
    }

    fn info(&self) -> Vec<u8> {
        let mut entries: Vec<(i16, Writer)> = Vec::new();
        let new = Writer::default;
        let list = self.versions.iter();
        let versions = list.fold(new().list(self.versions.len()), |w, v| w.text(v));
        entries.push((1, versions));
        entries.push((3, new().bytes(&[5; 16])));
        let options = [
            ("rk", Some(self.keeps)),
            ("up", Some(true)),
            ("uv", self.reader.map(|_| true)),
            ("clientPin", self.pins.then_some(!self.pin.is_empty())),
            ("pinUvAuthToken", self.tokens.then_some(true)),
        ];
        let options = options.iter().filter_map(|(name, on)| Some((name, (*on)?)));
        let count = options.clone().count();
        let options = options.fold(new().map(count), |w, (name, on)| w.text(name).flag(on));
        entries.push((4, options));
        let number = |n: i16| new().int(n);
        entries.extend(self.message.map(|n| (5, number(n))));
        let protocols = self.protocols.iter();
        let protocols = protocols.fold(new().list(self.protocols.len()), |w, p| w.int(*p));
        if !self.protocols.is_empty() {
            entries.push((6, protocols));
        }
        entries.extend(self.count.map(|n| (7, number(n))));
        entries.extend(self.name.map(|n| (8, number(n))));
        entries.extend(self.change.then(|| (12, new().flag(true))));
        entries.extend(self.least.map(|n| (13, number(n))));
        let map = new().map(entries.len()).done();
        entries.into_iter().fold(map, |mut all, (key, value)| {
            all.extend(new().int(key).done());
            all.extend(value.done());
            all
        })
    }
    fn protocol(&self, said: Item, at: i64) -> Result<Protocol, u8> {
        let number = said.at(at).and_then(Item::number).ok_or(0x14)?;
        // One that names none has the first.
        let all = &self.protocols[..];
        if !(if all.is_empty() { &[1] } else { all }).contains(&(number as i16)) {
            return Err(0x02);
        }
        Protocol::numbered(number).ok_or(0x02)
    }
    fn pin(&mut self, said: Item, touched: bool) -> Result<Vec<u8>, u8> {
        let protocol = self.protocol(said, 1)?;
        let new = Writer::default;
        let task = said.at(2).unwrap().number().unwrap();
        let uses = said.at(9).and_then(Item::number);
        match task {
            1 if self.row == 3 => {
                let tries = new().map(2).int(3).int(self.tries as i16);
                return Ok(tries.int(4).flag(true).done());
            }
            1 => return Ok(new().map(1).int(3).int(self.tries as i16).done()),
            2 => {
                let point = Point::of(&self.own).unwrap();
                let key = new().map(1).int(1).map(5).int(1).int(2).int(3).int(-25);
                let key = key.int(-1).int(1).int(-2).bytes(&point.0);
                return Ok(key.int(-3).bytes(&point.1).done());
            }
            5 => assert!(uses.is_none() && said.at(10).is_none()),
            6 | 9 if self.tokens => {
                assert!(uses.is_some_and(|uses| uses & !3 == 0 && uses != 0));
            }
            _ => return Err(0x3e),
        }
        let point = said.at(3).unwrap();
        let half = |name| -> [u8; 32] {
            let half = point.at(name).unwrap().bytes().unwrap();
            half.try_into().unwrap()
        };
        let point = Point(half(-2), half(-3));
        let Some(shared) = Shared::with(protocol, &self.own, &point) else {
            self.astray += 1;
            return Err(2);
        };
        if task == 6 {
            if !touched {
                return Err(0);
            }
            match self.reader {
                Some(0) => {}
                Some(status) => return Err(status),
                None => return Err(0x2b),
            }
        } else {
            if self.pin.is_empty() {
                return Err(0x35);
            }
            if self.tries == 0 {
                return Err(0x32);
            }
            if self.row == 3 {
                return Err(0x34);
            }
            self.tries -= 1;
            let hash = shared.open(said.at(6).unwrap().bytes().unwrap()).ok_or(2)?;
            if hash[..] != pin::hash(self.pin)[..] {
                self.own = PrivateKey::generate(&ECDH_P256).unwrap();
                self.row += 1;
                return Err(match (self.tries, self.row) {
                    (0, _) => 0x32,
                    (_, 3) => 0x34,
                    _ => 0x31,
                });
            }
            (self.tries, self.row) = (8, 0);
            if self.change {
                return Err(0x37);
            }
        }
        self.token = vec![0; 32];
        aws_lc_rs::rand::fill(&mut self.token).unwrap();
        self.uses = uses.unwrap_or(3);
        let site = said.at(10).and_then(Item::text);
        self.site = site.unwrap_or_default().into();
        let sealed = shared.seal(&self.token).unwrap();
        Ok(new().map(1).int(2).bytes(&sealed).done())
    }
    /// Whether its owner is known to be there. `at` is where the proof is,
    /// `uses` what it has to be good for.
    fn owner(&self, said: Item, hash: &[u8], at: i64, uses: u64, rp: &str) -> Result<bool, u8> {
        let Some(proof) = said.at(at).and_then(Item::bytes) else {
            let finger = said.at(if at == 8 { 7 } else { 5 });
            return match finger.and_then(|o| o.named("uv")).and_then(Item::flag) {
                Some(true) => match self.reader {
                    Some(0) => Ok(true),
                    Some(status) => Err(status),
                    None => Err(0x2b),
                },
                _ => Ok(false),
            };
        };
        let protocol = self.protocol(said, at + 1)?;
        let bound = self.tokens && !self.site.is_empty();
        if self.token.is_empty()
            || protocol.sign(&self.token, hash) != proof
            || self.uses & uses == 0
            || (bound && self.site != rp)
        {
            return Err(0x33);
        }
        Ok(true)
    }
    /// A touch uses a token up, since CTAP 2.1.
    fn spend(&mut self) {
        self.signed += 1;
        if self.tokens {
            self.uses = 0;
        }
    }
    fn listed(&self, said: Item, at: i64) -> Result<Option<Vec<Vec<u8>>>, u8> {
        let Some(list) = said.at(at) else {
            return Ok(None);
        };
        let ids = list.list().map(|credential| {
            assert_eq!(credential.named("type").unwrap().text(), Some("public-key"));
            credential.named("id").unwrap().bytes().unwrap().to_vec()
        });
        let ids: Vec<_> = ids.collect();
        assert!(!ids.is_empty());
        if ids.len() > self.count.unwrap_or(1) as usize {
            return Err(0x15);
        }
        if self.request.len() > self.message.unwrap_or(1024) as usize {
            return Err(0x39);
        }
        Ok(Some(ids))
    }
    fn known(&self, rp: &str, ids: Option<&[Vec<u8>]>, owner: bool) -> Vec<usize> {
        let fits = |p: &Passkey| {
            p.rp == rp && (owner || !p.hidden) && ids.is_none_or(|ids| ids.contains(&p.id))
        };
        (0..self.passkeys.len())
            .filter(|at| fits(&self.passkeys[*at]))
            .collect()
    }
    fn make(&mut self, said: Item, touched: bool) -> Result<Vec<u8>, u8> {
        let hash = said.at(1).unwrap().bytes().unwrap();
        let rp = said.at(2).unwrap().named("id").unwrap().text().unwrap();
        let user = said.at(3).unwrap().named("id").unwrap().bytes().unwrap();
        if said
            .at(8)
            .and_then(Item::bytes)
            .is_some_and(<[u8]>::is_empty)
        {
            return Err(match touched {
                false => 0,
                true if self.pin.is_empty() => 0x35,
                true => 0x31,
            });
        }
        let options = said.at(7).unwrap();
        assert!(options.named("up").is_none(), "forbidden here");
        assert_eq!(options.named("rk").unwrap().flag(), Some(true));
        if !self.keeps {
            return Err(0x2b);
        }
        let owner = self.owner(said, hash, 8, 1, rp)?;
        if !owner {
            return Err(0x36);
        }
        let listed = self.listed(said, 5)?;
        let known = listed.is_some_and(|ids| !self.known(rp, Some(&ids), true).is_empty());
        if !touched {
            return Err(0);
        }
        self.spend();
        if known {
            return Err(0x19);
        }
        if self.passkeys.len() == self.room {
            return Err(0x28);
        }
        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_ASN1_SIGNING;
        let pair = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(algorithm, pair.as_ref(), &rng).unwrap();
        let mut id = vec![0; self.names];
        aws_lc_rs::rand::fill(&mut id).unwrap();
        let point = pair.public_key().as_ref();
        let key = Writer::default().map(5).int(1).int(2).int(3).int(-7);
        let key = key.int(-1).int(1).int(-2).bytes(&point[1..33]);
        let key = key.int(-3).bytes(&point[33..]).done();
        let mut auth = digest(&SHA256, rp.as_bytes()).as_ref().to_vec();
        auth.push(0x45);
        auth.extend(self.signed.to_be_bytes());
        auth.extend([5; 16]);
        auth.extend((id.len() as u16).to_be_bytes());
        auth.extend_from_slice(&id);
        auth.extend(key);
        let signature = pair.sign(&rng, &[&auth[..], hash].concat()).unwrap();
        let answer = Writer::default().map(3).int(1).text("packed");
        let answer = answer.int(2).bytes(&auth).int(3).map(2);
        let answer = answer.text("alg").int(-7).text("sig");
        let answer = answer.bytes(signature.as_ref()).done();
        self.passkeys.push(Passkey {
            id,
            rp: rp.into(),
            user: user.to_vec(),
            pair,
            hidden: self.hides,
        });
        Ok(answer)
    }
    fn assert(&mut self, said: Item, touched: bool) -> Result<Vec<u8>, u8> {
        let rp = said.at(1).unwrap().text().unwrap();
        let hash = said.at(2).unwrap().bytes().unwrap();
        let present = said.at(5).unwrap().named("up").unwrap().flag().unwrap();
        let owner = self.owner(said, hash, 6, 2, rp)?;
        let listed = self.listed(said, 3)?;
        let known = self.known(rp, listed.as_deref(), owner);
        let Some(last) = known.last().copied() else {
            return Err(0x2e);
        };
        if present && !touched {
            return Err(0);
        }
        if present {
            self.spend();
        }
        let flags = u8::from(present) | u8::from(owner) << 2;
        let mut auth = digest(&SHA256, rp.as_bytes()).as_ref().to_vec();
        auth.push(flags);
        auth.extend(self.signed.to_be_bytes());
        let passkey = &self.passkeys[last];
        let signature = passkey
            .pair
            .sign(&SystemRandom::new(), &[&auth[..], hash].concat());
        let named = !(self.short && listed.as_ref().is_some_and(|ids| ids.len() == 1));
        let several = listed.is_none() && known.len() > 1;
        let answer = Writer::default();
        let mut answer = answer.map(3 + usize::from(named) + usize::from(several));
        if named {
            answer = answer.int(1).map(2).text("id").bytes(&passkey.id);
            answer = answer.text("type").text("public-key");
        }
        answer = answer.int(2).bytes(&auth).int(3);
        answer = answer.bytes(signature.unwrap().as_ref());
        answer = answer.int(4).map(1).text("id").bytes(&passkey.user);
        if several {
            answer = answer.int(5).int(known.len() as i16);
        }
        Ok(answer.done())
    }
}

/// The key as the client finds it. Both ends keep hold of it, so a test sees
/// what became of it.
#[derive(Clone)]
pub(crate) struct Memory(Arc<Mutex<Key>>);
impl Memory {
    pub(crate) fn new(key: Key) -> Self {
        Self(Arc::new(Mutex::new(key)))
    }
    /// Plugged in again, with so many wrong PINs left.
    pub(crate) fn replug(&self, tries: u64) {
        let mut key = self.key();
        (key.tries, key.row) = (tries, 0);
    }
    pub(crate) fn key(&self) -> MutexGuard<'_, Key> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
impl Wire for Memory {
    fn id(&self) -> u64 {
        self.key().number
    }
    fn send(&mut self, report: &[u8; 64]) -> Result<(), Lost> {
        let mut key = self.key();
        if key.gone {
            return Err(Lost::Gone);
        }
        key.hear(report);
        Ok(())
    }
    fn take(&mut self, wait: Duration) -> Result<Option<[u8; 64]>, Lost> {
        let mut key = self.key();
        if key.gone {
            return Err(Lost::Gone);
        }
        if let Some(report) = key.out.pop_front() {
            return Ok(Some(report));
        }
        match key.waits {
            Some(0) => {
                key.act(true);
                return Ok(key.out.pop_front());
            }
            Some(words) if words < u32::MAX => {
                key.waits = Some(words - 1);
                key.say(NUMBER, 0x3b, &[2]);
                return Ok(key.out.pop_front());
            }
            _ => {}
        }
        let blinks = key.waits.is_some();
        drop(key);
        std::thread::sleep(wait.min(Duration::from_millis(5)));
        let mut key = self.key();
        if blinks {
            key.say(NUMBER, 0x3b, &[2]);
        }
        Ok(key.out.pop_front())
    }
}
