//! A QR code for the one thing the account screens show as one: the otpauth
//! address of a new authenticator key. It is drawn on this device so the key
//! never travels to an image service. Every buffer that holds the address,
//! its codewords or modules is sized once and wiped when it is freed.
//!
//! A port of the web encoder (web/src/stellarr/lib/auth/qr.ts): byte mode,
//! error correction level M, the smallest version that fits and the mask
//! with the lowest penalty, as ISO/IEC 18004 describes them. The structure
//! follows the reference design of Project Nayuki's QR Code generator (MIT).
use zeroize::Zeroizing;

/// Error correction codewords per block, by version, for level M. Index 0 is unused.
const ECC_PER_BLOCK: [usize; 41] = [
    0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28,
    28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
];
/// Error correction blocks, by version, for level M. Index 0 is unused.
const ECC_BLOCKS: [usize; 41] = [
    0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23,
    25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49,
];
/// Level M in the two format bits.
const FORMAT_LEVEL_M: usize = 0;

/// The modules of a QR code, without the quiet zone.
pub struct Qr {
    size: usize,
    /// Row by row, 1 for a dark module.
    modules: Zeroizing<Vec<u8>>,
}
impl Qr {
    /// The QR code of the address the server gave with a new key, when it is
    /// an authenticator address for that very key.
    pub fn otpauth(address: &str, secret: &str) -> Option<Self> {
        let named = address.len() <= 512
            && address.is_ascii()
            && address.starts_with("otpauth://totp/")
            && address.split_once('?').is_some_and(|(_, query)| {
                query
                    .split('&')
                    .any(|pair| pair.strip_prefix("secret=") == Some(secret))
            });
        if !named {
            return None;
        }
        encode(address.as_bytes())
    }
    /// Modules on a side.
    pub fn size(&self) -> usize {
        self.size
    }
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x] != 0
    }
}
impl std::fmt::Debug for Qr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Qr({})", self.size)
    }
}

fn raw_modules(version: usize) -> usize {
    let mut result = (16 * version + 128) * version + 64;
    if version >= 2 {
        let alignments = version / 7 + 2;
        result -= (25 * alignments - 10) * alignments - 55;
        if version >= 7 {
            result -= 36;
        }
    }
    result
}

fn data_codewords(version: usize) -> usize {
    raw_modules(version) / 8 - ECC_PER_BLOCK[version] * ECC_BLOCKS[version]
}

// Reed-Solomon over GF(2^8) with the polynomial 0x11D.

fn multiply(x: u8, y: u8) -> u8 {
    let mut z = 0u32;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11d);
        z ^= ((u32::from(y) >> i) & 1) * u32::from(x);
    }
    z as u8
}

fn divisor(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            result[j] = multiply(result[j], root);
            if j + 1 < degree {
                result[j] ^= result[j + 1];
            }
        }
        root = multiply(root, 0x02);
    }
    result
}

fn remainder(data: &[u8], generator: &[u8]) -> Zeroizing<Vec<u8>> {
    let mut result = Zeroizing::new(vec![0u8; generator.len()]);
    for &byte in data {
        let factor = byte ^ result.remove(0);
        result.push(0);
        for (r, &c) in result.iter_mut().zip(generator) {
            *r ^= multiply(c, factor);
        }
    }
    result
}

fn with_error_correction(data: &[u8], version: usize) -> Zeroizing<Vec<u8>> {
    let blocks = ECC_BLOCKS[version];
    let ecc_length = ECC_PER_BLOCK[version];
    let raw = raw_modules(version) / 8;
    let short_blocks = blocks - raw % blocks;
    let short_length = raw / blocks;
    let generator = divisor(ecc_length);
    let mut all = Vec::with_capacity(blocks);
    let mut k = 0;
    for i in 0..blocks {
        let length = short_length - ecc_length + usize::from(i >= short_blocks);
        // Data, a padding byte for a short block and the error correction.
        let mut block = Zeroizing::new(Vec::with_capacity(short_length + 1));
        block.extend_from_slice(&data[k..k + length]);
        k += length;
        let ecc = remainder(&block, &generator);
        if i < short_blocks {
            block.push(0);
        }
        block.extend_from_slice(&ecc);
        all.push(block);
    }
    let mut result = Zeroizing::new(Vec::with_capacity(raw));
    for i in 0..all[0].len() {
        for (j, block) in all.iter().enumerate() {
            // The padding byte of each short block is not part of the code.
            if i != short_length - ecc_length || j >= short_blocks {
                result.push(block[i]);
            }
        }
    }
    result
}

fn append(bits: &mut Vec<u8>, value: usize, length: usize) {
    for i in (0..length).rev() {
        bits.push(((value >> i) & 1) as u8);
    }
}

fn data_bytes(bytes: &[u8], version: usize) -> Zeroizing<Vec<u8>> {
    let capacity = data_codewords(version) * 8;
    let mut bits = Zeroizing::new(Vec::with_capacity(capacity));
    append(&mut bits, 0b0100, 4);
    append(&mut bits, bytes.len(), if version <= 9 { 8 } else { 16 });
    for &byte in bytes {
        append(&mut bits, byte.into(), 8);
    }
    let terminator = 4.min(capacity - bits.len());
    append(&mut bits, 0, terminator);
    let fill = (8 - bits.len() % 8) % 8;
    append(&mut bits, 0, fill);
    let mut pad = 0xec;
    while bits.len() < capacity {
        append(&mut bits, pad, 8);
        pad ^= 0xec ^ 0x11;
    }
    Zeroizing::new(
        bits.chunks(8)
            .map(|byte| byte.iter().fold(0u8, |sum, &bit| (sum << 1) | bit))
            .collect(),
    )
}

struct Matrix {
    version: usize,
    size: usize,
    dark: Zeroizing<Vec<u8>>,
    reserved: Vec<bool>,
}

impl Matrix {
    fn new(version: usize) -> Self {
        let size = version * 4 + 17;
        Self {
            version,
            size,
            dark: Zeroizing::new(vec![0; size * size]),
            reserved: vec![false; size * size],
        }
    }

    fn at(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x] != 0
    }

    fn fixed(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.size + x;
        self.dark[i] = dark.into();
        self.reserved[i] = true;
    }

    fn function_patterns(&mut self) {
        for i in 0..self.size {
            self.fixed(6, i, i % 2 == 0);
            self.fixed(i, 6, i % 2 == 0);
        }
        self.finder(3, 3);
        self.finder(self.size - 4, 3);
        self.finder(3, self.size - 4);
        let positions = self.alignment_positions();
        let last = positions.len().saturating_sub(1);
        for (i, &x) in positions.iter().enumerate() {
            for (j, &y) in positions.iter().enumerate() {
                let corner = (i == 0 && j == 0) || (i == 0 && j == last) || (i == last && j == 0);
                if !corner {
                    self.alignment(x, y);
                }
            }
        }
        self.format(0);
        self.version_bits();
    }

    fn finder(&mut self, x: usize, y: usize) {
        let side = self.size as i32;
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let distance = dx.abs().max(dy.abs());
                let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                if (0..side).contains(&xx) && (0..side).contains(&yy) {
                    self.fixed(xx as usize, yy as usize, distance != 2 && distance != 4);
                }
            }
        }
    }

    fn alignment(&mut self, x: usize, y: usize) {
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let (xx, yy) = ((x as i32 + dx) as usize, (y as i32 + dy) as usize);
                self.fixed(xx, yy, dx.abs().max(dy.abs()) != 1);
            }
        }
    }

    fn alignment_positions(&self) -> Vec<usize> {
        if self.version == 1 {
            return Vec::new();
        }
        let count = self.version / 7 + 2;
        let step = if self.version == 32 {
            26
        } else {
            (self.version * 4 + 4).div_ceil(count * 2 - 2) * 2
        };
        let mut result = vec![6];
        let mut position = self.size - 7;
        while result.len() < count {
            result.insert(1, position);
            position = position.saturating_sub(step);
        }
        result
    }

    fn format(&mut self, mask: usize) {
        let data = (FORMAT_LEVEL_M << 3) | mask;
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = ((data << 10) | rem) ^ 0x5412;
        let bit = |i: usize| ((bits >> i) & 1) != 0;
        let size = self.size;
        for i in 0..=5 {
            self.fixed(8, i, bit(i));
        }
        self.fixed(8, 7, bit(6));
        self.fixed(8, 8, bit(7));
        self.fixed(7, 8, bit(8));
        for i in 9..15 {
            self.fixed(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.fixed(size - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.fixed(8, size - 15 + i, bit(i));
        }
        self.fixed(8, size - 8, true);
    }

    fn version_bits(&mut self) {
        if self.version < 7 {
            return;
        }
        let mut rem = self.version;
        for _ in 0..12 {
            rem = (rem << 1) ^ ((rem >> 11) * 0x1f25);
        }
        let bits = (self.version << 12) | rem;
        for i in 0..18 {
            let dark = ((bits >> i) & 1) != 0;
            let a = self.size - 11 + i % 3;
            let b = i / 3;
            self.fixed(a, b, dark);
            self.fixed(b, a, dark);
        }
    }

    fn codewords(&mut self, codewords: &[u8]) {
        let mut i = 0;
        let mut right = self.size - 1;
        loop {
            if right == 6 {
                right = 5;
            }
            for vertical in 0..self.size {
                for j in 0..2 {
                    let x = right - j;
                    let upward = ((right + 1) & 2) == 0;
                    let y = if upward {
                        self.size - 1 - vertical
                    } else {
                        vertical
                    };
                    let at = y * self.size + x;
                    if !self.reserved[at] && i < codewords.len() * 8 {
                        self.dark[at] = (codewords[i >> 3] >> (7 - (i & 7))) & 1;
                        i += 1;
                    }
                }
            }
            if right < 3 {
                break;
            }
            right -= 2;
        }
    }

    fn mask(&mut self, mask: usize) {
        for y in 0..self.size {
            for x in 0..self.size {
                let at = y * self.size + x;
                if self.reserved[at] {
                    continue;
                }
                let flip = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => (x * y) % 2 + (x * y) % 3 == 0,
                    6 => ((x * y) % 2 + (x * y) % 3) % 2 == 0,
                    _ => ((x + y) % 2 + (x * y) % 3) % 2 == 0,
                };
                if flip {
                    self.dark[at] ^= 1;
                }
            }
        }
    }

    /// The four penalty rules of the standard; the mask with the lowest total is used.
    fn penalty(&self) -> usize {
        const FINDER_LIKE: [u8; 7] = [1, 0, 1, 1, 1, 0, 1];
        let n = self.size;
        let mut score = 0;
        let mut line = Zeroizing::new(vec![0u8; n]);
        for i in 0..n {
            for row in [true, false] {
                for (k, module) in line.iter_mut().enumerate() {
                    *module = if row {
                        self.dark[i * n + k]
                    } else {
                        self.dark[k * n + i]
                    };
                }
                let mut run = 1;
                for k in 1..=n {
                    if k < n && line[k] == line[k - 1] {
                        run += 1;
                        continue;
                    }
                    if run >= 5 {
                        score += 3 + (run - 5);
                    }
                    run = 1;
                }
                for k in 0..=n - 7 {
                    if !FINDER_LIKE
                        .iter()
                        .enumerate()
                        .all(|(o, &v)| line[k + o] == v)
                    {
                        continue;
                    }
                    let light_before = k >= 4 && (1..=4).all(|d| line[k - d] == 0);
                    let light_after = k + 11 <= n && (7..=10).all(|d| line[k + d] == 0);
                    if light_before || light_after {
                        score += 40;
                    }
                }
            }
        }
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let colour = self.at(x, y);
                if colour == self.at(x + 1, y)
                    && colour == self.at(x, y + 1)
                    && colour == self.at(x + 1, y + 1)
                {
                    score += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|&&m| m != 0).count();
        let total = n * n;
        // An odd side never splits the modules evenly, so the step is at least one.
        score += ((dark * 20).abs_diff(total * 10).div_ceil(total)).saturating_sub(1) * 10;
        score
    }
}

/// The modules of a QR code for `bytes`, or none when it does not fit the
/// largest version. An otpauth address fits in version 6 to 10.
fn encode(bytes: &[u8]) -> Option<Qr> {
    let version = (1..=40).find(|&version| {
        let header = 4 + if version <= 9 { 8 } else { 16 };
        header + bytes.len() * 8 <= data_codewords(version) * 8
    })?;
    let codewords = with_error_correction(&data_bytes(bytes, version), version);
    let mut best: Option<(usize, Matrix)> = None;
    for mask in 0..8 {
        let mut matrix = Matrix::new(version);
        matrix.function_patterns();
        matrix.codewords(&codewords);
        matrix.mask(mask);
        matrix.format(mask);
        let score = matrix.penalty();
        if best.as_ref().is_none_or(|(lowest, _)| score < *lowest) {
            best = Some((score, matrix));
        }
    }
    let (_, matrix) = best?;
    Some(Qr {
        size: matrix.size,
        modules: matrix.dark,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const URI: &str = "otpauth://totp/Stellarr%3Amaja?secret=JBSWY3DPEHPK3PXP&issuer=Stellarr&algorithm=SHA1&digits=6&period=30";

    /// The web test's fingerprint: rows of 0 and 1, joined by newlines, the
    /// first 16 hex digits of their SHA-256.
    fn fingerprint(qr: &Qr) -> String {
        let rows: Vec<String> = (0..qr.size())
            .map(|y| {
                (0..qr.size())
                    .map(|x| if qr.dark(x, y) { '1' } else { '0' })
                    .collect()
            })
            .collect();
        let digest = ring::digest::digest(&ring::digest::SHA256, rows.join("\n").as_bytes());
        digest.as_ref()[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn draws_the_matrices_the_web_encoder_draws() {
        // A real QR decoder read the first two when the web encoder was
        // written, and the web test pins them. The web encoder gave the
        // other two: an address with a real 32-letter key, at version 7 with
        // its version bits and six alignment patterns, and a longer one at
        // version 10 with a 16-bit length.
        let key = format!(
            "otpauth://totp/Stellarr%3Amaja?secret={}&issuer=Stellarr&algorithm=SHA1&digits=6&period=30",
            "DEMOEXAMPLEONLYX".repeat(2)
        );
        let long = format!("{URI}&image=https%3A%2F%2F{}", "a".repeat(60));
        for (text, size, expected) in [
            ("Hello", 21, "23ee6cfca3dbe1d4"),
            (URI, 41, "8c364602b3f46fb2"),
            (key.as_str(), 45, "0d74e16fcf6c4e37"),
            (long.as_str(), 57, "707bec35bbb72cb2"),
        ] {
            let qr = encode(text.as_bytes()).unwrap();
            assert_eq!(qr.size(), size, "{text}");
            assert_eq!(fingerprint(&qr), expected, "{text}");
        }
    }

    #[test]
    fn places_the_finder_patterns_and_the_dark_module() {
        let qr = encode(URI.as_bytes()).unwrap();
        let n = qr.size();
        let finder =
            |x0: usize, y0: usize| (0..7).all(|i| qr.dark(x0 + i, y0) && qr.dark(x0 + i, y0 + 6));
        assert!(finder(0, 0));
        assert!(finder(n - 7, 0));
        assert!(finder(0, n - 7));
        assert!(qr.dark(8, n - 8));
    }

    #[test]
    fn refuses_text_that_no_version_holds() {
        assert!(encode("x".repeat(3000).as_bytes()).is_none());
    }

    #[test]
    fn draws_only_an_authenticator_address_for_the_shown_key() {
        let secret = "JBSWY3DPEHPK3PXP";
        assert_eq!(Qr::otpauth(URI, secret).map(|qr| qr.size()), Some(41));
        assert!(Qr::otpauth(URI, "AAAAAAAAAAAAAAAA").is_none());
        assert!(Qr::otpauth(&URI.replace("totp", "hotp"), secret).is_none());
        assert!(Qr::otpauth(&URI.replace("otpauth://", "https://"), secret).is_none());
        assert!(Qr::otpauth(&format!("{URI}ł"), secret).is_none());
        assert!(Qr::otpauth("otpauth://totp/Stellarr", secret).is_none());
        assert_eq!(format!("{:?}", Qr::otpauth(URI, secret).unwrap()), "Qr(41)");
    }
}
