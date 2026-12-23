//! CBOR as CTAP2 has it: lengths ahead of what they count, and nothing nested
//! deep. What a key sends is read in place, so no memory is set aside for a
//! length it names.

/// CTAP2 nests four deep; a little more does no harm.
const DEEPEST: u8 = 8;

/// One item, known to be whole.
#[derive(Clone, Copy)]
pub(super) struct Item<'a>(&'a [u8]);

/// An item's kind, the number in its head, and the bytes after the head.
fn head(bytes: &[u8]) -> Option<(u8, u64, &[u8])> {
    let (first, rest) = bytes.split_first()?;
    let (number, rest) = match first & 31 {
        small @ 0..=23 => (u64::from(small), rest),
        size @ 24..=27 => {
            let (number, rest) = rest.split_at_checked(1 << (size - 24))?;
            let number = number.iter().fold(0, |n, b| (n << 8) | u64::from(*b));
            (number, rest)
        }
        // Lengths left open, which CTAP2 forbids.
        _ => return None,
    };
    Some((first >> 5, number, rest))
}
/// What follows the item that `bytes` begin with.
fn past(bytes: &[u8], deep: u8) -> Option<&[u8]> {
    let (kind, number, mut rest) = head(bytes)?;
    let within = match kind {
        2 | 3 => return rest.get(usize::try_from(number).ok()?..),
        4 => number,
        5 => number.checked_mul(2)?,
        6 => 1,
        _ => 0,
    };
    // Each round takes a byte at least, so the number alone costs nothing.
    for _ in 0..within {
        rest = past(rest, deep.checked_sub(1)?)?;
    }
    Some(rest)
}

impl<'a> Item<'a> {
    /// The item that `bytes` begin with, and what follows it.
    pub(super) fn first(bytes: &'a [u8]) -> Option<(Self, &'a [u8])> {
        let rest = past(bytes, DEEPEST)?;
        let (item, rest) = bytes.split_at_checked(bytes.len() - rest.len())?;
        Some((Self(item), rest))
    }
    fn body(self, wanted: u8) -> Option<(u64, &'a [u8])> {
        let (kind, number, rest) = head(self.0)?;
        (kind == wanted).then_some((number, rest))
    }
    pub(super) fn number(self) -> Option<u64> {
        Some(self.body(0)?.0)
    }
    /// A number that may be below zero, as COSE's names are.
    pub(super) fn signed(self) -> Option<i64> {
        match head(self.0)? {
            (0, number, _) => i64::try_from(number).ok(),
            (1, number, _) => Some(-1 - i64::try_from(number).ok()?),
            _ => None,
        }
    }
    pub(super) fn bytes(self) -> Option<&'a [u8]> {
        Some(self.body(2)?.1)
    }
    pub(super) fn text(self) -> Option<&'a str> {
        std::str::from_utf8(self.body(3)?.1).ok()
    }
    pub(super) fn flag(self) -> Option<bool> {
        match self.body(7)?.0 {
            20 => Some(false),
            21 => Some(true),
            _ => None,
        }
    }
    /// What a list holds; nothing if this is no list.
    pub(super) fn list(self) -> Items<'a> {
        let (left, rest) = self.body(4).unwrap_or_default();
        Items { left, rest }
    }
    fn entry(self, wanted: impl Fn(Self) -> bool) -> Option<Self> {
        let (pairs, rest) = self.body(5)?;
        let left = pairs.checked_mul(2)?;
        let mut items = Items { left, rest };
        while let (Some(key), Some(value)) = (items.next(), items.next()) {
            if wanted(key) {
                return Some(value);
            }
        }
        None
    }
    /// What a map holds under a number.
    pub(super) fn at(self, key: i64) -> Option<Self> {
        self.entry(|item| item.signed() == Some(key))
    }
    /// What a map holds under a word.
    pub(super) fn named(self, key: &str) -> Option<Self> {
        self.entry(|item| item.text() == Some(key))
    }
}
pub(super) struct Items<'a> {
    left: u64,
    rest: &'a [u8],
}
impl<'a> Iterator for Items<'a> {
    type Item = Item<'a>;
    fn next(&mut self) -> Option<Item<'a>> {
        self.left = self.left.checked_sub(1)?;
        let (item, rest) = Item::first(self.rest)?;
        self.rest = rest;
        Some(item)
    }
}

/// Writes a message. Whoever fills a map gives its keys in CTAP2's order:
/// the shorter first, then the lower.
#[derive(Default)]
pub(super) struct Writer(Vec<u8>);
impl Writer {
    /// A request, which begins with the command's code.
    pub(super) fn command(code: u8) -> Self {
        Self(vec![code])
    }
    fn head(mut self, kind: u8, number: u16) -> Self {
        let kind = kind << 5;
        match number {
            0..=23 => self.0.push(kind | number as u8),
            24..=0xff => self.0.extend([kind | 24, number as u8]),
            _ => {
                self.0.push(kind | 25);
                self.0.extend(number.to_be_bytes());
            }
        }
        self
    }
    /// A run of bytes, or of letters. A longer one than a message holds is
    /// never written.
    fn run(self, kind: u8, bytes: &[u8]) -> Self {
        let bytes = &bytes[..bytes.len().min(0xffff)];
        let mut writer = self.head(kind, bytes.len() as u16);
        writer.0.extend_from_slice(bytes);
        writer
    }
    pub(super) fn int(self, number: i16) -> Self {
        if number < 0 {
            self.head(1, !number as u16)
        } else {
            self.head(0, number as u16)
        }
    }
    pub(super) fn bytes(self, bytes: &[u8]) -> Self {
        self.run(2, bytes)
    }
    pub(super) fn text(self, text: &str) -> Self {
        self.run(3, text.as_bytes())
    }
    pub(super) fn list(self, items: usize) -> Self {
        self.head(4, items as u16)
    }
    pub(super) fn map(self, pairs: usize) -> Self {
        self.head(5, pairs as u16)
    }
    pub(super) fn flag(self, on: bool) -> Self {
        self.head(7, 20 + u16::from(on))
    }
    pub(super) fn done(self) -> Vec<u8> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(bytes: &[u8]) -> Option<Item<'_>> {
        Item::first(bytes)
            .filter(|(_, rest)| rest.is_empty())
            .map(|(item, _)| item)
    }

    #[test]
    fn a_message_reads_as_it_was_written() {
        let long = [5; 300];
        let written = Writer::default()
            .map(4)
            .int(1)
            .bytes(&long)
            .int(-25)
            .list(3)
            .int(23)
            .int(24)
            .int(-257)
            .text("up")
            .flag(false)
            .text("łza")
            .flag(true)
            .done();
        let item = whole(&written).unwrap();
        assert_eq!(item.at(1).unwrap().bytes().unwrap(), long);
        let list: Vec<_> = item.at(-25).unwrap().list().map(Item::signed).collect();
        assert_eq!(list, [Some(23), Some(24), Some(-257)]);
        assert_eq!(item.named("up").unwrap().flag(), Some(false));
        assert_eq!(item.named("łza").unwrap().flag(), Some(true));
        assert!(item.at(2).is_none() && item.named("uv").is_none());
        // Each kind answers only for itself.
        let list = item.at(-25).unwrap();
        assert!(list.at(1).is_none() && list.bytes().is_none() && list.text().is_none());
        assert!(list.number().is_none() && list.flag().is_none());
        assert_eq!(item.list().count(), 0);
    }

    #[test]
    fn what_is_cut_short_open_or_nested_deep_is_no_item() {
        let whole_one = Writer::default().map(1).text("id").bytes(&[1; 40]).done();
        for length in 0..whole_one.len() {
            assert!(Item::first(&whole_one[..length]).is_none(), "{length}");
        }
        for bad in [
            // Lengths far past the end, up to the largest there is.
            &[0x5a, 0xff, 0xff, 0xff, 0xff][..],
            &[0x5b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1],
            &[0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1],
            &[0xbb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1, 1],
            // Lengths left open, and heads that mean nothing.
            &[0x5f, 0x41, 1, 0xff],
            &[0x9f, 0xff],
            &[0xbf, 0xff],
            &[0xff],
            &[0x1c],
        ] {
            assert!(Item::first(bad).is_none(), "{bad:x?}");
        }
        assert!(whole(&[&[0x81; 8][..], &[1]].concat()).is_some());
        assert!(whole(&[&[0x81; 9][..], &[1]].concat()).is_none());
        assert!(whole(&[0x81; 7000]).is_none());
        // Below what fits a signed number, and letters that are none.
        let low = [0x3b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
        assert!(whole(&low).unwrap().signed().is_none());
        assert!(whole(&[0x61, 0xff]).unwrap().text().is_none());
    }
}
