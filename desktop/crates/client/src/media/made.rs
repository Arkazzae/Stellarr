//! Files made for tests: MP4 and WebM put together from pieces of sound and
//! picture, in the orders recorders and sites write them.

/// Which way an MP4 is written.
#[derive(Clone, Copy, Default)]
pub(crate) struct Order {
    /// The index behind the pictures, as phones write it.
    pub index_last: bool,
    /// Places of eight bytes, as in files over 4 GB.
    pub wide: bool,
    /// Seconds of nothing before the tracks.
    pub delay: u32,
}
/// One track: pieces of half a second, each with how many samples it holds.
pub(crate) struct Track {
    pub pieces: Vec<(u32, Vec<u8>)>,
    pub kind: Kind,
}
pub(crate) enum Kind {
    /// Two channels of 16 bits.
    Sound { hz: u32 },
    Pictures {
        /// `vp08`, for one.
        codec: [u8; 4],
        /// What else describes the codec, as an atom, or nothing.
        setup: Vec<u8>,
        size: (u16, u16),
        rate: u32,
        /// Bytes in each picture.
        sizes: Vec<u32>,
        /// The pictures that need none before them, counted from one.
        whole: Vec<u32>,
    },
}

pub(crate) fn atom(name: &[u8; 4], inside: &[&[u8]]) -> Vec<u8> {
    let inside = inside.concat();
    let size = (inside.len() as u32 + 8).to_be_bytes();
    [&size[..], name, &inside].concat()
}
/// Numbers of four bytes, one after another.
fn words(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|n| n.to_be_bytes()).collect()
}
const TURN: [u32; 9] = [1 << 16, 0, 0, 0, 1 << 16, 0, 0, 0, 1 << 30];

impl Track {
    /// Ticks a second, and ticks in a sample.
    fn pace(&self) -> (u32, u32) {
        match self.kind {
            Kind::Sound { hz } => (hz, 1),
            Kind::Pictures { rate, .. } => (rate * 512, 512),
        }
    }
    fn samples(&self) -> u32 {
        self.pieces.iter().map(|(n, _)| n).sum()
    }
    /// Length in `scale` ticks a second.
    fn long(&self, scale: u32) -> u32 {
        let (own, each) = self.pace();
        (u64::from(self.samples()) * u64::from(each) * u64::from(scale) / u64::from(own)) as u32
    }
    fn atom(&self, n: u32, places: &[u64], order: Order) -> Vec<u8> {
        let (scale, each) = self.pace();
        let (kind, about, entry, size) = match &self.kind {
            Kind::Sound { hz } => {
                let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
                entry.extend([0, 2, 0, 16, 0, 0, 0, 0]);
                entry.extend((hz << 16).to_be_bytes());
                let about = atom(b"smhd", &[&[0; 8]]);
                (b"soun", about, atom(b"sowt", &[&entry]), (0, 0))
            }
            Kind::Pictures {
                codec, setup, size, ..
            } => {
                let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1];
                entry.extend([0; 16]);
                entry.extend(size.0.to_be_bytes());
                entry.extend(size.1.to_be_bytes());
                entry.extend(words(&[72 << 16, 72 << 16, 0]));
                entry.extend([0, 1]);
                entry.extend([0; 32]);
                entry.extend([0, 24, 0xff, 0xff]);
                entry.extend(setup);
                let about = atom(b"vmhd", &[&[0, 0, 0, 1], &[0; 8]]);
                (b"vide", about, atom(codec, &[&entry]), *size)
            }
        };
        let long = self.long(1000);
        let mut head = words(&[7, 0, 0, n, 0, long, 0, 0, 0, 0]);
        head.extend(words(&TURN));
        head.extend(words(&[u32::from(size.0) << 16, u32::from(size.1) << 16]));
        let mut table = atom(b"stsd", &[&words(&[0, 1]), &entry]);
        table.extend(atom(b"stts", &[&words(&[0, 1, self.samples(), each])]));
        let sizes = match &self.kind {
            Kind::Sound { .. } => words(&[0, 4, self.samples()]),
            Kind::Pictures { sizes, whole, .. } => {
                let count = whole.len() as u32;
                table.extend(atom(b"stss", &[&words(&[0, count]), &words(whole)]));
                [words(&[0, 0, sizes.len() as u32]), words(sizes)].concat()
            }
        };
        let runs = self.pieces.iter().zip(1..);
        let runs: Vec<_> = runs.flat_map(|((n, _), at)| [at, *n, 1]).collect();
        let count = self.pieces.len() as u32;
        table.extend(atom(b"stsc", &[&words(&[0, count]), &words(&runs)]));
        table.extend(atom(b"stsz", &[&sizes]));
        let places: Vec<u8> = places
            .iter()
            .flat_map(|at| at.to_be_bytes()[if order.wide { 0 } else { 4 }..].to_vec())
            .collect();
        let name = if order.wide { b"co64" } else { b"stco" };
        table.extend(atom(name, &[&words(&[0, count]), &places]));
        let own = atom(b"dref", &[&words(&[0, 1]), &atom(b"url ", &[&words(&[1])])]);
        let minf = [about, atom(b"dinf", &[&own]), atom(b"stbl", &[&table])].concat();
        let mdhd = atom(
            b"mdhd",
            &[&words(&[0, 0, 0, scale, self.long(scale), 0x55c4_0000])],
        );
        let hdlr = atom(b"hdlr", &[&[0; 8], kind, &[0; 13]]);
        let edits = if order.delay > 0 {
            let edits = [
                0,
                2,
                order.delay * 1000,
                u32::MAX,
                1 << 16,
                long,
                0,
                1 << 16,
            ];
            atom(b"edts", &[&atom(b"elst", &[&words(&edits)])])
        } else {
            vec![]
        };
        let mdia = atom(b"mdia", &[&mdhd, &hdlr, &atom(b"minf", &[&minf])]);
        atom(b"trak", &[&atom(b"tkhd", &[&head]), &edits, &mdia])
    }
}
pub(crate) fn mp4(tracks: &[Track], order: Order) -> Vec<u8> {
    let kind = atom(b"ftyp", &[b"isom\0\0\x02\0isom"]);
    let index = |places: &[Vec<u64>]| {
        let long = tracks.iter().map(|t| t.long(1000)).max().unwrap_or(0);
        let mut head = words(&[0, 0, 0, 1000, long + order.delay * 1000, 1 << 16]);
        head.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        head.extend(words(&TURN));
        head.extend([0; 24]);
        head.extend(words(&[tracks.len() as u32 + 1]));
        let each = tracks.iter().zip(places).zip(1..);
        let traks = each.map(|((track, places), n)| track.atom(n, places, order));
        let traks: Vec<u8> = traks.flatten().collect();
        atom(b"moov", &[&atom(b"mvhd", &[&head]), &traks])
    };
    let mut places: Vec<Vec<u64>> = tracks.iter().map(|t| vec![0; t.pieces.len()]).collect();
    let before = if order.index_last {
        0
    } else {
        index(&places).len()
    };
    let start = (kind.len() + before + 8) as u64;
    // Half a second of each track in turn.
    let mut media = Vec::new();
    for n in 0..tracks.iter().map(|t| t.pieces.len()).max().unwrap_or(0) {
        for (track, places) in tracks.iter().zip(&mut places) {
            if let Some((_, bytes)) = track.pieces.get(n) {
                places[n] = start + media.len() as u64;
                media.extend(bytes);
            }
        }
    }
    let (index, media) = (index(&places), atom(b"mdat", &[&media]));
    if order.index_last {
        [kind, media, index].concat()
    } else {
        [kind, index, media].concat()
    }
}

/// The frames of an AV1 stream in IVF as MP4 and AVIF hold them, without
/// the mark of time before each, and the atom that describes them.
pub(crate) fn av1(ivf: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>) {
    let (mut frames, mut rest) = (Vec::new(), &ivf[32..]);
    while let [a, b, c, d, ..] = *rest {
        let end = 12 + u32::from_le_bytes([a, b, c, d]) as usize;
        frames.push(rest[14..end].to_vec());
        rest = &rest[end..];
    }
    // The first frame begins with what is said of all of them.
    let whole = &frames[0][..2 + usize::from(frames[0][1])];
    let setup = atom(b"av1C", &[&[0x81, 0, 0x0c, 0], whole]);
    (frames, setup)
}
/// How an AVIF picture is put together.
#[derive(Clone, Copy)]
pub(crate) struct Still {
    /// Width and height of the coded frame.
    pub size: (u32, u32),
    /// The same frame this many times side by side and one below another,
    /// and the size that is cut out of them.
    pub tiles: Option<([u8; 2], (u32, u32))>,
    /// The frame's light says how solid the picture is.
    pub clear: bool,
    /// Quarter turns against the clock.
    pub turn: u8,
}
pub(crate) fn avif((frames, setup): &(Vec<Vec<u8>>, Vec<u8>), still: Still) -> Vec<u8> {
    const WHOLE: u16 = 1;
    const CLEAR: u16 = 2;
    let frame = &frames[0];
    let (count, size) = match still.tiles {
        Some(([across, down], size)) => (u16::from(across) * u16::from(down), size),
        None => (0, still.size),
    };
    let grid: Vec<u8> = still.tiles.map_or(vec![], |([across, down], (w, h))| {
        let sides = [(w as u16).to_be_bytes(), (h as u16).to_be_bytes()];
        [&[0, 0, down - 1, across - 1][..], sides.as_flattened()].concat()
    });
    let tiles = 3..3 + count;
    // Number, whether it is the grid, and whether it stays hidden.
    let mut items = vec![(WHOLE, count > 0, false)];
    items.extend(still.clear.then_some((CLEAR, false, true)));
    items.extend(tiles.clone().map(|n| (n, false, true)));
    let short = |n: u16| n.to_be_bytes();
    let list = |all: &[u16]| {
        all.iter()
            .flat_map(|n| n.to_be_bytes())
            .collect::<Vec<u8>>()
    };
    let kind = atom(b"ftyp", &[b"avif\0\0\0\0avifmif1miaf"]);
    let index = |start: usize| {
        let mut places = vec![0, 0, 0, 0, 0x44, 0];
        places.extend(short(items.len() as u16));
        let mut named = vec![0; 4];
        named.extend(short(items.len() as u16));
        for (n, joined, hidden) in &items {
            let (at, long) = match joined {
                true => (start, grid.len()),
                false => (start + grid.len(), frame.len()),
            };
            places.extend(list(&[*n, 0, 1]));
            places.extend(words(&[at as u32, long as u32]));
            let kind = if *joined { b"grid" } else { b"av01" };
            let about = [2, 0, 0, u8::from(*hidden)];
            named.extend(atom(b"infe", &[&about, &list(&[*n, 0]), kind, &[0]]));
        }
        // What the items are like, each by its place from one on.
        let extent = |(w, h): (u32, u32)| atom(b"ispe", &[&words(&[0, w, h])]);
        let like = [
            extent(size),
            extent(still.size),
            setup.clone(),
            atom(b"pixi", &[&[0, 0, 0, 0, 3, 8, 8, 8]]),
            atom(b"irot", &[&[still.turn]]),
            atom(
                b"auxC",
                &[b"\0\0\0\0urn:mpeg:mpegB:cicp:systems:auxiliary:alpha\0"],
            ),
        ];
        let mut has = words(&[0, items.len() as u32]);
        for (n, joined, _) in &items {
            has.extend(short(*n));
            has.extend(match *n {
                WHOLE if *joined => &[3u8, 1, 4, 0x85][..],
                WHOLE => &[4, 1, 0x83, 4, 0x85],
                CLEAR => &[4, 1, 0x83, 0x85, 0x86],
                _ => &[3, 2, 0x83, 4],
            });
        }
        let mut leads = vec![0; 4];
        if count > 0 {
            let to = list(&tiles.clone().collect::<Vec<_>>());
            leads.extend(atom(b"dimg", &[&list(&[WHOLE, count]), &to]));
        }
        if still.clear {
            leads.extend(atom(b"auxl", &[&list(&[CLEAR, 1, WHOLE])]));
        }
        let hdlr = atom(b"hdlr", &[&[0; 8], b"pict", &[0; 13]]);
        let main = atom(b"pitm", &[&[0; 4], &short(WHOLE)]);
        let like = atom(
            b"iprp",
            &[&atom(b"ipco", &[&like.concat()]), &atom(b"ipma", &[&has])],
        );
        let all = [
            hdlr,
            main,
            atom(b"iloc", &[&places]),
            atom(b"iinf", &[&named]),
            atom(b"iref", &[&leads]),
            like,
        ];
        atom(b"meta", &[&[0; 4], &all.concat()])
    };
    let start = kind.len() + index(0).len() + 8;
    [kind, index(start), atom(b"mdat", &[&grid, frame])].concat()
}

/// Seconds of sound, each with a tone of its own as in `memo::scale`, left
/// and right alike.
pub(crate) fn scale(hz: u32, seconds: usize) -> Vec<[f32; 2]> {
    let tone = |i: usize| {
        let (second, t) = (i / hz as usize, (i % hz as usize) as f64 / f64::from(hz));
        let tone = (400 + 20 * second) as f64;
        [(0.3 * (std::f64::consts::TAU * tone * t).sin()) as f32; 2]
    };
    (0..seconds * hz as usize).map(tone).collect()
}
pub(crate) fn sound(hz: u32, pairs: &[[f32; 2]]) -> Track {
    let bytes = |piece: &[[f32; 2]]| {
        let samples = piece.as_flattened().iter();
        samples
            .flat_map(|x| ((x * 32_767.) as i16).to_le_bytes())
            .collect()
    };
    let pieces = pairs.chunks(hz as usize / 2);
    Track {
        pieces: pieces.map(|p| (p.len() as u32, bytes(p))).collect(),
        kind: Kind::Sound { hz },
    }
}

/// An element with `inside` in it, whose size takes four bytes.
pub(crate) fn element(id: u32, inside: &[&[u8]]) -> Vec<u8> {
    let id = id.to_be_bytes();
    let id = &id[id.iter().position(|b| *b != 0).unwrap_or(3)..];
    let inside = inside.concat();
    let size = (inside.len() as u32 | 0x1000_0000).to_be_bytes();
    [id, &size, &inside].concat()
}
/// Where a WebM has its Cues. With them last its clusters begin with a
/// checksum, as FFmpeg writes both.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Cues {
    First,
    Last,
    Missing,
}
/// Opus in WebM, a second in each cluster. `packets` are of 20 ms.
pub(crate) fn webm(head: &[u8], packets: &[Vec<u8>], cues: Cues) -> Vec<u8> {
    let number = |n: usize| (n as u32).to_be_bytes();
    let info = element(0x1549_a966, &[&element(0x2a_d7b1, &[&number(1_000_000)])]);
    let track = [
        element(0xd7, &[&[1]]),
        element(0x73c5, &[&[1]]),
        element(0x83, &[&[2]]),
        element(0x86, &[b"A_OPUS"]),
        element(0x63a2, &[head]),
        element(0xe1, &[&element(0xb5, &[&48_000f32.to_be_bytes()])]),
    ];
    let tracks = element(0x1654_ae6b, &[&element(0xae, &[&track.concat()])]);
    let clusters = packets.chunks(50).zip(0..).map(|(second, n): (_, usize)| {
        let block = |(packet, n): (&Vec<u8>, u16)| {
            element(0xa3, &[&[0x81], &(n * 20).to_be_bytes(), &[0x80], packet])
        };
        let blocks: Vec<u8> = second.iter().zip(0..).flat_map(block).collect();
        let sum = match cues {
            Cues::Last => element(0xbf, &[&[0; 4]]),
            _ => vec![],
        };
        let time = element(0xe7, &[&number(n * 1000)]);
        element(0x1f43_b675, &[&sum, &time, &blocks])
    });
    let clusters: Vec<Vec<u8>> = clusters.collect();
    // Every number in them takes as many bytes, so only their size matters.
    let points = |start: usize| {
        let mut at = start;
        let points = clusters
            .iter()
            .zip(0..)
            .flat_map(|(cluster, n): (_, usize)| {
                let place = [element(0xf7, &[&[1]]), element(0xf1, &[&number(at)])].concat();
                at += cluster.len();
                element(
                    0xbb,
                    &[
                        &element(0xb3, &[&number(n * 1000)]),
                        &element(0xb7, &[&place]),
                    ],
                )
            });
        element(0x1c53_bb6b, &[&points.collect::<Vec<_>>()])
    };
    let seek = |at: usize| {
        let place = [
            element(0x53ab, &[&0x1c53_bb6b_u32.to_be_bytes()]),
            element(0x53ac, &[&number(at)]),
        ];
        element(0x114d_9b74, &[&element(0x4dbb, &[&place.concat()])])
    };
    let about = [info, tracks].concat();
    let all: usize = clusters.iter().map(Vec::len).sum();
    let inside = match cues {
        Cues::First => {
            let start = about.len() + points(0).len();
            [about, points(start), clusters.concat()].concat()
        }
        Cues::Last => {
            let start = seek(0).len() + about.len();
            [seek(start + all), about, clusters.concat(), points(start)].concat()
        }
        Cues::Missing => [about, clusters.concat()].concat(),
    };
    let kind = element(0x1a45_dfa3, &[&element(0x4282, &[b"webm"])]);
    [kind, element(0x1853_8067, &[&inside])].concat()
}

/// A file with some of its bytes changed or its end cut off, another way for
/// every `seed`.
pub(crate) fn broken(file: &[u8], seed: u64) -> Vec<u8> {
    let mut n = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut next = |below: usize| {
        n ^= n << 13;
        n ^= n >> 7;
        n ^= n << 17;
        n as usize % below.max(1)
    };
    let mut file = file.to_vec();
    if next(4) == 0 {
        file.truncate(next(file.len()));
    }
    for _ in 0..next(6) + 1 {
        // Most of what describes a file is near one of its ends.
        let at = match next(3) {
            0 => next(file.len().min(1024)),
            1 => file.len().saturating_sub(1 + next(file.len().min(4096))),
            _ => next(file.len()),
        };
        let value = [0, 0xff, 0x7f, 0x80, next(256) as u8][next(5)];
        if let Some(byte) = file.get_mut(at) {
            *byte = value;
        }
    }
    file
}
