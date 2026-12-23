//! FIDO2 with a USB key where the system lends an app no hand: CTAP2 from the
//! list of plugged-in keys to the answer the instance checks. All that a key
//! says is a stranger's word: lengths are bounded, and none of it is shown.
use super::*;
use aws_lc_rs::agreement::{ECDH_P256, PrivateKey};
use cbor::{Item, Writer};
use channel::{Channel, LONGEST};
use pin::{Point, Protocol, Shared};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

mod cbor;
mod channel;
#[cfg(test)]
pub(super) mod memory;
mod pin;
#[cfg(test)]
mod tests;

pub(super) use channel::{Lost, Watch, Wire};

const NO_KEY: &str = "Podłącz klucz sprzętowy do portu USB i spróbuj ponownie. Na Macu nie działa tu Touch ID ani klucze z iCloud.";
const UNPLUGGED: &str = "Klucz sprzętowy został odłączony. Podłącz go i spróbuj ponownie.";
const BUSY: &str = "Klucza używa teraz inny program. Zamknij go i spróbuj ponownie.";
const BROKEN: &str = "Klucz sprzętowy nie odpowiada, jak powinien. Odłącz go, podłącz ponownie i spróbuj jeszcze raz.";
const OLD: &str = "Ten klucz sprzętowy nie obsługuje FIDO2. Użyj innego klucza.";
const UNFIT: &str = "Ten klucz sprzętowy nie zapisze klucza dostępu. Użyj innego klucza.";
const FULL: &str = "Na kluczu sprzętowym nie ma już miejsca. Usuń z niego zbędny klucz dostępu w programie producenta.";
const ADDED: &str = "Ten klucz sprzętowy jest już dodany do Twojego konta.";
const NOTHING: &str = "Na tym kluczu sprzętowym nie ma klucza dostępu do tego serwera.";
const SEVERAL: &str = "Wybierz konto przez logowanie hasłem i użyj klucza w drugim kroku.";
const NEEDED: &str = "Wymagany PIN klucza FIDO2.";
const UNSET: &str = "Ten klucz sprzętowy nie ma jeszcze PIN-u. Ustaw go w programie producenta albo w ustawieniach przeglądarki.";
const CHANGE: &str = "Ten klucz sprzętowy wymaga zmiany PIN-u. Zmień go w programie producenta albo w ustawieniach przeglądarki.";
const BLOCKED: &str = "PIN klucza jest zablokowany. Klucz trzeba wyzerować w programie producenta, co usunie zapisane na nim klucze dostępu.";
const REPLUG: &str =
    "Za dużo błędnych PIN-ów z rzędu. Odłącz klucz, podłącz go ponownie i spróbuj jeszcze raz.";
const FINGER: &str = "Klucz nie rozpoznał odcisku palca. Spróbuj ponownie albo wpisz PIN klucza.";
const NO_FINGER: &str = "Klucz nie przyjmuje teraz odcisku palca. Wpisz PIN klucza.";
/// What a wrong PIN says, from two tries left.
const LEFT: [&str; 6] = [
    "Błędny PIN klucza. Zostało prób: 2.",
    "Błędny PIN klucza. Zostało prób: 3.",
    "Błędny PIN klucza. Zostało prób: 4.",
    "Błędny PIN klucza. Zostało prób: 5.",
    "Błędny PIN klucza. Zostało prób: 6.",
    "Błędny PIN klucza. Zostało prób: 7.",
];
const WRONG: &str = "Błędny PIN klucza. Kolejne błędy mogą zablokować klucz.";
const LAST: &str = "Została ostatnia próba PIN-u. Kolejny błędny PIN zablokuje klucz, a wyzerowanie go usunie wszystkie zapisane na nim klucze dostępu. Wpisz PIN jeszcze raz tylko wtedy, gdy masz pewność.";

/// Why a key was not used, and what that leaves the page with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Fail {
    /// The step is over.
    End(&'static str),
    /// The person can mend it, and try again on the same page.
    Mend(&'static str),
    /// One try of the PIN is left, and none was sent now. The number is the
    /// key's: only a PIN typed again after this is let through to it.
    LastTry(&'static str, u64),
}
impl Fail {
    pub(super) fn say(self) -> &'static str {
        match self {
            Self::End(why) | Self::Mend(why) | Self::LastTry(why, _) => why,
        }
    }
}
/// Why a request came to nothing: the way to the key, or its own refusal.
#[derive(Clone, Copy, PartialEq, Debug)]
enum No {
    Lost(Lost),
    Said(u8),
}
const GARBLED: No = No::Lost(Lost::Broken);
impl From<Lost> for No {
    fn from(lost: Lost) -> Self {
        Self::Lost(lost)
    }
}
impl From<No> for Fail {
    fn from(no: No) -> Self {
        Self::Mend(match no {
            // Not touched in time, or refused on the key itself.
            No::Lost(Lost::Stopped) | No::Said(0x27 | 0x2d | 0x2f | 0x3a) => {
                return Self::End(CLOSED);
            }
            No::Lost(Lost::Gone) => UNPLUGGED,
            No::Lost(Lost::Busy) | No::Said(0x06) => BUSY,
            No::Lost(Lost::Old) => OLD,
            No::Said(0x19) => ADDED,
            No::Said(0x22 | 0x2e) => NOTHING,
            No::Said(0x26 | 0x2b | 0x2c) => UNFIT,
            No::Said(0x28) => FULL,
            No::Said(0x31) => WRONG,
            No::Said(0x32) => BLOCKED,
            No::Said(0x34) => REPLUG,
            No::Said(0x35) => UNSET,
            No::Said(0x36) => NEEDED,
            No::Said(0x37) => CHANGE,
            No::Said(0x3c) => NO_FINGER,
            No::Said(0x3f) => FINGER,
            No::Lost(Lost::Broken) | No::Said(_) => BROKEN,
        })
    }
}

/// A whole answer, and nothing after it.
fn item(body: &[u8]) -> Result<Item<'_>, No> {
    match Item::first(body) {
        Some((item, [])) => Ok(item),
        _ => Err(GARBLED),
    }
}

/// What a key says of itself.
struct Info {
    /// Can be asked for a touch and nothing else, since CTAP 2.1.
    selects: bool,
    /// Keeps passkeys on itself, so one is found without its name.
    keeps: bool,
    /// Has a reader, with a finger in it.
    reader: bool,
    /// Has a PIN, or could.
    pin: Option<bool>,
    /// Hands out tokens for one use and one site, since CTAP 2.1.
    tokens: bool,
    protocol: Protocol,
    /// The most it takes at once: credentials, bytes of one's name, and bytes
    /// of a request.
    count: usize,
    name: usize,
    message: usize,
    change: bool,
    least: u64,
}
impl Info {
    fn parse(item: Item) -> Option<Self> {
        let number = |key, default| item.at(key).and_then(Item::number).unwrap_or(default);
        let length = |key, default| usize::try_from(number(key, default)).unwrap_or(LONGEST);
        let options = item.at(4);
        let option = |name| options.and_then(|all| all.named(name)).and_then(Item::flag);
        let (mut speaks, mut selects) = (false, false);
        for version in item.at(1)?.list().filter_map(Item::text) {
            speaks |= version.starts_with("FIDO_2_");
            selects |=
                version.starts_with("FIDO_2_") && !matches!(version, "FIDO_2_0" | "FIDO_2_1_PRE");
        }
        // The key's own order is the one it would rather have.
        let protocol = match item.at(6) {
            Some(all) => all
                .list()
                .filter_map(Item::number)
                .find_map(Protocol::numbered)?,
            None => Protocol::One,
        };
        speaks.then_some(Self {
            selects,
            keeps: option("rk") == Some(true),
            reader: option("uv") == Some(true),
            pin: option("clientPin")
                .filter(|_| option("noMcGaPermissionsWithClientPin") != Some(true)),
            tokens: option("pinUvAuthToken") == Some(true),
            protocol,
            // One that names no number may take no more than one.
            count: length(7, 1).max(1),
            name: length(8, 1023),
            message: length(5, 1024).clamp(1024, LONGEST),
            change: item.at(12).and_then(Item::flag) == Some(true),
            least: number(13, 4),
        })
    }
    /// The credentials this key could hold, in parts it takes at once with
    /// `room` bytes left for them.
    fn parts<'a>(&self, ids: &'a [Vec<u8>], room: usize) -> Vec<Vec<&'a [u8]>> {
        let mut parts: Vec<Vec<&[u8]>> = Vec::new();
        let mut left = 0;
        for id in ids.iter().filter(|id| id.len() <= self.name) {
            // A name with the words around it.
            let size = id.len() + 23;
            match parts.last_mut() {
                Some(part) if part.len() < self.count && size <= left => {
                    part.push(id);
                    left -= size;
                }
                _ => {
                    parts.push(vec![id]);
                    left = room.saturating_sub(size);
                }
            }
        }
        parts
    }
}

/// What shows a key that its owner is there. Wiped with the one use it has.
enum Proof {
    Token(Protocol, Zeroizing<Vec<u8>>),
    /// The key looks at a finger with the request itself, before CTAP 2.1.
    Reader,
    /// Nothing, which asks a key for a touch and no more.
    Empty(Protocol),
}
impl Proof {
    fn entries(&self) -> usize {
        match self {
            Self::Token(..) | Self::Empty(_) => 2,
            Self::Reader => 0,
        }
    }
    /// The entries that end a request, from number `at` on.
    fn end(&self, request: Writer, hash: &[u8], at: i16) -> Writer {
        let (protocol, signed) = match self {
            Self::Token(protocol, token) => (protocol, protocol.sign(token, hash)),
            Self::Empty(protocol) => (protocol, Vec::new()),
            Self::Reader => return request,
        };
        let request = request.int(at).bytes(&signed);
        request.int(at + 1).int(*protocol as i16)
    }
}

fn credentials(request: Writer, list: &[&[u8]]) -> Writer {
    list.iter().fold(request.list(list.len()), |request, id| {
        request
            .map(2)
            .text("id")
            .bytes(id)
            .text("type")
            .text("public-key")
    })
}
/// authenticatorMakeCredential. A touch goes without saying here, and a key
/// refuses to be asked for it.
fn enrol(rp: &str, user: &User, hash: &[u8], list: &[&[u8]], proof: &Proof) -> Writer {
    // Keys keep no more of a name than this, and an old one refuses more.
    let cut = |name: &str| name[..name.floor_char_boundary(64)].to_owned();
    let mut request = Writer::command(1)
        .map(5 + usize::from(!list.is_empty()) + proof.entries())
        .int(1)
        .bytes(hash)
        .int(2)
        .map(2)
        .text("id")
        .text(rp)
        .text("name")
        .text(rp)
        .int(3)
        .map(3)
        .text("id")
        .bytes(&user.id)
        .text("name")
        .text(&cut(&user.name))
        .text("displayName")
        .text(&cut(&user.display))
        .int(4)
        .list(1)
        .map(2)
        .text("alg")
        .int(-7)
        .text("type")
        .text("public-key");
    if !list.is_empty() {
        request = credentials(request.int(5), list);
    }
    let finger = matches!(proof, Proof::Reader);
    request = request.int(7).map(1 + usize::from(finger));
    request = request.text("rk").flag(true);
    if finger {
        request = request.text("uv").flag(true);
    }
    proof.end(request, hash, 8)
}
/// authenticatorGetAssertion. Without a touch it only says whether the key
/// holds one of the list.
fn sign_in(rp: &str, hash: &[u8], list: &[&[u8]], proof: &Proof, touch: bool) -> Writer {
    let mut request = Writer::command(2)
        .map(3 + usize::from(!list.is_empty()) + proof.entries())
        .int(1)
        .text(rp)
        .int(2)
        .bytes(hash);
    if !list.is_empty() {
        request = credentials(request.int(3), list);
    }
    let finger = touch && matches!(proof, Proof::Reader);
    request = request.int(5).map(1 + usize::from(finger));
    request = request.text("up").flag(touch);
    if finger {
        request = request.text("uv").flag(true);
    }
    proof.end(request, hash, 6)
}

/// The key a new credential is signed with is ES256, and nothing but the
/// extensions the flags speak of follows it.
fn es256(flags: u8, bytes: &[u8]) -> bool {
    let Some((key, rest)) = Item::first(bytes) else {
        return false;
    };
    let is = |name, wanted| key.at(name).and_then(Item::signed) == Some(wanted);
    let half = |name| {
        key.at(name)
            .and_then(Item::bytes)
            .is_some_and(|half| half.len() == 32)
    };
    let ends = if flags & 0x80 == 0 {
        rest.is_empty()
    } else {
        item(rest).is_ok()
    };
    is(1, 2) && is(3, -7) && is(-1, 1) && half(-2) && half(-3) && ends
}
/// A key's last answer as the instance takes it, once it has passed the checks
/// every system's answer does.
fn accept(options: &Options, list: &[&[u8]], body: &[u8]) -> Result<Value, Fail> {
    let said = item(body)?;
    let auth = said.at(2).and_then(Item::bytes).ok_or(GARBLED)?;
    let answer = if options.user.is_some() {
        let (id, key) = match auth.get(53..) {
            Some([a, b, rest @ ..]) => rest.split_at_checked(u16::from_be_bytes([*a, *b]).into()),
            _ => None,
        }
        .ok_or(GARBLED)?;
        if !es256(auth[32], key) {
            return Err(Fail::Mend(UNFIT));
        }
        options.response(id, auth, &[], &[])
    } else {
        // Counted only if the key was asked for whatever it has.
        if list.is_empty() && said.at(5).and_then(Item::number).is_some_and(|n| n > 1) {
            return Err(Fail::End(SEVERAL));
        }
        let id = match (said.at(1), list) {
            (Some(credential), _) => credential.named("id").and_then(Item::bytes),
            // It may leave the name out if only one was asked for.
            (None, [only]) => Some(*only),
            _ => None,
        }
        .ok_or(GARBLED)?;
        let signature = said.at(3).and_then(Item::bytes).ok_or(GARBLED)?;
        let handle = said
            .at(4)
            .and_then(|user| user.named("id"))
            .and_then(Item::bytes);
        options.response(id, auth, signature, handle.unwrap_or_default())
    };
    answer.map_err(Fail::End)
}

/// A key with a channel of its own.
struct Key {
    channel: Channel,
    info: Info,
}
impl Key {
    fn greet(wire: Box<dyn Wire>, watch: &Watch) -> Result<Self, No> {
        let mut channel = Channel::open(wire, watch)?;
        let answer = channel.ask(vec![4], watch)?;
        let [0, body @ ..] = &answer[..] else {
            return Err(No::Lost(Lost::Old));
        };
        let info = Info::parse(item(body)?).ok_or(No::Lost(Lost::Old))?;
        Ok(Self { channel, info })
    }
    /// What a key says to a request it carries out.
    fn ask(&mut self, request: Writer, watch: &Watch) -> Result<Vec<u8>, No> {
        let mut answer = self.channel.ask(request.done(), watch)?;
        match answer.first() {
            Some(0) => {
                answer.remove(0);
                Ok(answer)
            }
            Some(status) => Err(No::Said(*status)),
            None => Err(GARBLED),
        }
    }

    /// authenticatorClientPIN, with `more` entries after the first two.
    fn pin_request(&self, task: i16, more: usize) -> Writer {
        Writer::command(6)
            .map(2 + more)
            .int(1)
            .int(self.info.protocol as i16)
            .int(2)
            .int(task)
    }
    /// How many wrong PINs are left, one at least.
    fn tries(&mut self, watch: &Watch) -> Result<u64, No> {
        let body = self.ask(self.pin_request(1, 0), watch)?;
        let said = item(&body)?;
        if said.at(4).and_then(Item::flag) == Some(true) {
            return Err(No::Said(0x34));
        }
        match said.at(3).and_then(Item::number).ok_or(GARBLED)? {
            0 => Err(No::Said(0x32)),
            tries => Ok(tries),
        }
    }
    /// A token for this one ceremony, by the PIN's hash or by a finger. It is
    /// bound to the site and to what it is for where the key can do that.
    fn token(
        &mut self,
        options: &Options,
        hash: Option<&[u8; 16]>,
        watch: &Watch,
    ) -> Result<Proof, No> {
        let protocol = self.info.protocol;
        let body = self.ask(self.pin_request(2, 0), watch)?;
        let theirs = item(&body)?.at(1).ok_or(GARBLED)?;
        let half =
            |name| -> Option<[u8; 32]> { theirs.at(name).and_then(Item::bytes)?.try_into().ok() };
        let theirs = Point(half(-2).ok_or(GARBLED)?, half(-3).ok_or(GARBLED)?);
        let own = PrivateKey::generate(&ECDH_P256).map_err(|_| GARBLED)?;
        let ours = Point::of(&own).ok_or(GARBLED)?;
        let shared = Shared::with(protocol, &own, &theirs).ok_or(GARBLED)?;

        let bound = self.info.tokens;
        let task = match hash {
            None => 6,
            Some(_) if bound => 9,
            Some(_) => 5,
        };
        let more = 1 + usize::from(hash.is_some()) + 2 * usize::from(bound);
        let mut request = self
            .pin_request(task, more)
            .int(3)
            .map(5)
            .int(1)
            .int(2)
            .int(3)
            .int(-25)
            .int(-1)
            .int(1)
            .int(-2)
            .bytes(&ours.0)
            .int(-3)
            .bytes(&ours.1);
        if let Some(hash) = hash {
            request = request.int(6).bytes(&shared.seal(hash).ok_or(GARBLED)?);
        }
        if bound {
            let make = options.user.is_some();
            // Making one looks for those already there, which is signing in.
            let uses = i16::from(make) + 2 * i16::from(!make || !options.ids.is_empty());
            request = request.int(9).int(uses).int(10).text(&options.rp);
        }
        let body = self.ask(request, watch)?;
        let sealed = item(&body)?.at(2).and_then(Item::bytes).ok_or(GARBLED)?;
        let token = shared.open(sealed).and_then(|token| protocol.token(token));
        Ok(Proof::Token(protocol, token.ok_or(GARBLED)?))
    }
    /// What a PIN meets with this many tries left.
    fn left(&self, tries: u64) -> Fail {
        match tries {
            1 => Fail::LastTry(LAST, self.channel.id()),
            2..=7 => Fail::Mend(LEFT[tries as usize - 2]),
            _ => Fail::Mend(WRONG),
        }
    }
    fn prove(
        &mut self,
        options: &Options,
        typed: &str,
        consent: Option<u64>,
        watch: &Watch,
    ) -> Result<Proof, Fail> {
        if typed.is_empty() || self.info.pin != Some(true) {
            return match self.info {
                Info {
                    reader: true,
                    tokens: true,
                    ..
                } => Ok(self.token(options, None, watch)?),
                Info { reader: true, .. } => Ok(Proof::Reader),
                Info {
                    pin: Some(true), ..
                } => Err(Fail::Mend(NEEDED)),
                _ => Err(Fail::Mend(UNSET)),
            };
        }
        if self.info.change {
            return Err(Fail::Mend(CHANGE));
        }
        let typed = pin::shaped(typed, self.info.least).map_err(Fail::Mend)?;
        let tries = self.tries(watch)?;
        if tries == 1 && consent != Some(self.channel.id()) {
            return Err(self.left(tries));
        }
        match self.token(options, Some(&pin::hash(&typed)), watch) {
            Err(No::Said(0x31)) => {
                let tries = self.tries(watch)?;
                Err(self.left(tries))
            }
            proof => Ok(proof?),
        }
    }
    /// The part with a credential this key holds, found without a touch.
    fn find<'a>(
        &mut self,
        rp: &str,
        parts: &'a [Vec<&'a [u8]>],
        proof: &Proof,
        watch: &Watch,
    ) -> Result<Option<&'a [&'a [u8]]>, No> {
        for part in parts {
            match self.ask(sign_in(rp, &[0; 32], part, proof, false), watch) {
                Ok(_) => return Ok(Some(part)),
                Err(No::Said(0x22 | 0x2e)) => {}
                Err(no) => return Err(no),
            }
        }
        Ok(None)
    }
    fn perform(
        &mut self,
        options: &Options,
        typed: &str,
        consent: Option<u64>,
        watch: &Watch,
    ) -> Result<Value, Fail> {
        if options.user.is_some() && !self.info.keeps {
            return Err(Fail::Mend(UNFIT));
        }
        let proof = self.prove(options, typed, consent, watch)?;
        let hash = digest(&SHA256, &options.client);
        let request = |list: &[&[u8]]| match &options.user {
            Some(user) => enrol(&options.rp, user, hash.as_ref(), list, &proof),
            None => sign_in(&options.rp, hash.as_ref(), list, &proof, true),
        };
        let room = self
            .info
            .message
            .saturating_sub(request(&[]).done().len() + 4);
        let parts = self.info.parts(&options.ids, room);
        let list = match &parts[..] {
            [all] => &all[..],
            _ => self
                .find(&options.rp, &parts, &proof, watch)?
                .unwrap_or_default(),
        };
        // One that is on the key already goes along even so: the key says so
        // once it is touched. None to sign in with needs no touch.
        if options.user.is_none() && list.is_empty() && !options.ids.is_empty() {
            return Err(Fail::Mend(NOTHING));
        }
        let body = self.ask(request(list), watch)?;
        accept(options, list, &body)
    }
    /// Asks for a touch that means nothing but "this one".
    fn beckon(&mut self) -> Result<(), No> {
        let request = if self.info.selects {
            Writer::command(11)
        } else if self.info.pin.is_some() {
            // Keys had no word for it before: with an empty proof they take a
            // touch and make nothing.
            let nobody = User {
                id: vec![0],
                name: "nobody".into(),
                display: "nobody".into(),
            };
            let proof = Proof::Empty(self.info.protocol);
            enrol("touch.invalid", &nobody, &[0; 32], &[], &proof)
        } else {
            return Err(No::Said(0x35));
        };
        self.channel.begin(request.done()).map_err(No::from)
    }
}

/// With several keys plugged in, the one that is touched. No other is given
/// the PIN, whose tries it would take.
fn choose(keys: Vec<Key>, watch: &Watch) -> Result<Key, Fail> {
    let mut lost = No::Lost(Lost::Stopped);
    let mut waiting = Vec::new();
    for mut key in keys {
        match key.beckon() {
            Ok(()) => waiting.push(key),
            Err(no) => lost = no,
        }
    }
    while !waiting.is_empty() && !watch.over() {
        for at in (0..waiting.len()).rev() {
            let key: &mut Key = &mut waiting[at];
            let heard = match key.channel.poll(Duration::from_millis(10)) {
                Ok(None) => continue,
                Ok(Some(answer)) => match answer.first() {
                    // Touched. The older way ends in a word about the PIN,
                    // which was not sent.
                    Some(0 | 0x31 | 0x33 | 0x35) => return Ok(waiting.swap_remove(at)),
                    // It tired of waiting; the person has not.
                    Some(0x2f | 0x3a) => key.beckon(),
                    Some(status) => Err(No::Said(*status)),
                    None => Err(GARBLED),
                },
                Err(gone) => Err(gone.into()),
            };
            if let Err(no) = heard {
                lost = no;
                waiting.swap_remove(at);
            }
        }
    }
    Err(if watch.over() {
        Fail::End(CLOSED)
    } else {
        lost.into()
    })
}

/// One ceremony with the keys that are plugged in. `consent` is the key whose
/// last try the person has been told of and typed the PIN again for.
pub(super) fn run(
    wires: Vec<Box<dyn Wire>>,
    options: &Options,
    pin: &Secret,
    consent: Option<u64>,
    watch: &Watch,
) -> Result<Value, Fail> {
    let mut keys = Vec::new();
    let mut lost = None;
    for wire in wires {
        match Key::greet(wire, watch) {
            Ok(key) => keys.push(key),
            Err(no @ No::Lost(Lost::Stopped)) => return Err(no.into()),
            // Of several that fail, one that might have done says why.
            Err(no) if matches!(lost, None | Some(No::Lost(Lost::Old))) => lost = Some(no),
            Err(_) => {}
        }
    }
    if keys.is_empty() {
        return Err(lost.map_or(Fail::Mend(NO_KEY), Fail::from));
    }
    // One that cannot be spoken to now may still be the one that was meant.
    let sure = matches!(lost, None | Some(No::Lost(Lost::Old)));
    let mut key = if keys.len() == 1 && sure {
        keys.remove(0)
    } else {
        choose(keys, watch)?
    };
    key.perform(options, pin.reveal(), consent, watch)
}
