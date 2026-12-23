use super::*;
use crate::{
    media::made::{self, Cues, Kind, Order, Track, broken},
    voice::memo,
};
use std::io::Cursor;

fn laid(file: &[u8], pieces: Vec<Piece>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut laid = Laid::new(Cursor::new(file), pieces);
    laid.read_to_end(&mut out).unwrap();
    out
}

#[test]
fn pieces_read_as_one_file_and_can_be_gone_back_in() {
    let file = b"0123456789";
    let pieces = || {
        vec![
            Piece::Part(0..2),
            Piece::Made(b"ab".to_vec()),
            Piece::Part(5..5),
            Piece::Part(7..10),
        ]
    };
    assert_eq!(laid(file, pieces()), b"01ab789");
    let mut all = Laid::new(Cursor::new(file), pieces());
    let mut two = [0; 2];
    for (at, seen) in [(3, b"b7"), (0, b"01"), (5, b"89")] {
        all.seek(SeekFrom::Start(at)).unwrap();
        all.read_exact(&mut two).unwrap();
        assert_eq!(&two, seen);
    }
    assert_eq!(all.seek(SeekFrom::Current(-3)).unwrap(), 4);
    assert_eq!(all.seek(SeekFrom::End(0)).unwrap(), 7);
    assert_eq!(all.read(&mut two).unwrap(), 0);
    // A part that reaches past the file ends where the file does.
    assert_eq!(laid(file, vec![Piece::Part(8..20)]), b"89");
}

/// A film without pictures: a tone a second, for 40 seconds.
fn film(order: Order) -> Vec<u8> {
    made::mp4(&[made::sound(16_000, &made::scale(16_000, 40))], order)
}
fn plan(file: &[u8], from: f64, here: u64) -> Option<mp4::Plan> {
    let size = file.len() as u64;
    mp4::plan(&mut Cursor::new(file), size, from, |_| here).unwrap()
}

#[test]
fn an_index_behind_the_sound_moves_before_it() {
    for wide in [false, true] {
        let order = |index_last| Order {
            index_last,
            wide,
            delay: 0,
        };
        let (early, late) = (film(order(false)), film(order(true)));
        assert!(plan(&early, 0., 0).is_none(), "in order already");
        let plan = plan(&late, 0., 0).unwrap();
        assert!(plan.cut.is_none());
        assert!(laid(&late, plan.pieces) == early);
    }
    assert!(plan(b"\x1a\x45\xdf\xa3webm and more", 0., 0).is_none());
}

#[test]
fn a_jump_leaves_out_what_lies_before_it_and_the_index_leads_there() {
    for (index_last, wide, delay) in [(false, false, 0), (true, false, 0), (true, true, 3)] {
        let file = film(Order {
            index_last,
            wide,
            delay,
        });
        let plan = plan(&file, 30., 0).unwrap();
        assert!(plan.cut.is_some_and(|n| n >= 32 * 1024));
        let short = laid(&file, plan.pieces);
        let gone = file.len() - short.len();
        // 30 of 40 seconds, but for what is looked at first.
        let second = 16_000 * 4;
        assert!(
            ((25 - delay as usize) * second..30 * second).contains(&gone),
            "{gone} bytes left out"
        );
        // A piece of the wanted second is where the new index says.
        let index = short.windows(4).position(|w| w == b"stco" || w == b"co64");
        let (at, each) = (index.unwrap() + 12, if wide { 8 } else { 4 });
        let piece = (30 - delay as usize) * 2;
        let place = &short[at + piece * each..][..each];
        let place = place.iter().fold(0, |n, b| n << 8 | usize::from(*b));
        let whole = made::sound(16_000, &made::scale(16_000, 40));
        assert!(short[place..].starts_with(&whole.pieces[piece].1));
    }
    // Near the beginning there is nothing to leave out.
    let file = film(Order::default());
    assert!(plan(&file, 0.6, 0).is_none());
    // What is here already stays, so that more can be looked at.
    let cut = |here| plan(&file, 30., here).unwrap().cut.unwrap();
    assert!(cut(1_000_000) > cut(0) + 800_000);
}

#[test]
fn a_film_goes_on_from_the_whole_picture_before_the_wanted_second() {
    // Two pictures a second, one in ten whole, each of a byte of its own.
    const LONG: usize = 8000;
    let pictures: Vec<_> = (100..180u8).map(|n| vec![n; LONG]).collect();
    let track = Track {
        pieces: pictures.iter().map(|p| (1, p.clone())).collect(),
        kind: Kind::Pictures {
            codec: *b"vp08",
            setup: vec![],
            size: (320, 180),
            rate: 2,
            sizes: vec![LONG as u32; 80],
            whole: (0..8).map(|n| 10 * n + 1).collect(),
        },
    };
    let sound = made::sound(16_000, &made::scale(16_000, 40));
    let file = made::mp4(&[track, sound], Order::default());
    let short = laid(&file, plan(&file, 33., 0).unwrap().pieces);
    let there = |n: usize| short.windows(LONG).any(|w| w == pictures[n]);
    // The picture of second 33 needs all from the whole one of second 30.
    assert_eq!([40, 59, 60, 66].map(there), [false, false, true, true]);
}

#[test]
fn a_webm_goes_on_from_the_cluster_its_cues_name() {
    let (head, packets) = memo::packets(&memo::scale(20));
    for cues in [Cues::First, Cues::Last] {
        let file = made::webm(&head, &packets, cues);
        let size = file.len() as u64;
        let jump = |from| webm::jump(&mut Cursor::new(&file), size, from).unwrap();
        for (from, at) in [(1., 1.), (7.5, 7.), (19.9, 19.)] {
            let jump = jump(from).unwrap();
            assert_eq!(jump.at, at);
            let short = laid(&file, jump.pieces);
            assert!(short.len() < file.len());
            let cluster = 0x1f43_b675_u32.to_be_bytes();
            let first = short.windows(4).position(|w| w == cluster).unwrap();
            let sum = if cues == Cues::Last { 9 } else { 0 };
            let time = &short[first + 8 + sum..][..9];
            assert_eq!(time[..5], [0xe7, 0x10, 0, 0, 4]);
            assert_eq!(time[5..], ((at * 1000.) as u32).to_be_bytes());
        }
        assert!(jump(0.5).is_none(), "the first cluster is where it is");
    }
    let file = made::webm(&head, &packets, Cues::Missing);
    let size = file.len() as u64;
    let none = webm::jump(&mut Cursor::new(&file), size, 10.).unwrap();
    assert!(none.is_none());
}

#[test]
fn an_ogg_goes_on_from_a_page_shortly_before() {
    let file = memo::scale(60);
    let size = file.len() as u64;
    for from in [3., 20.5, 59.] {
        let jump = ogg::jump(&mut Cursor::new(&file), size, from).unwrap();
        let jump = jump.unwrap();
        assert!(
            (from - 2.1..=from).contains(&jump.at),
            "{from}: {}",
            jump.at
        );
        let short = laid(&file, jump.pieces);
        assert!(short.starts_with(b"OggS") && short.len() < file.len());
    }
    let near = ogg::jump(&mut Cursor::new(&file), size, 0.5).unwrap();
    assert!(near.is_none());
    // Vorbis names its own rate. This one is too short to go anywhere.
    let vorbis = include_bytes!("../../voice/audio/sound/stereo-vorbis.ogg");
    let size = vorbis.len() as u64;
    assert!(
        ogg::jump(&mut Cursor::new(vorbis), size, 0.1)
            .unwrap()
            .is_none()
    );
}

/// Whatever a file holds, looking for a way through it ends, and what comes
/// out is no longer than the file with an index of its own.
#[test]
fn broken_files_end_the_search() {
    let (head, packets) = memo::packets(&memo::scale(8));
    let files = [
        made::webm(&head, &packets, Cues::First),
        made::webm(&head, &packets, Cues::Last),
        memo::scale(8),
        film(Order::default()),
        film(Order {
            index_last: true,
            wide: true,
            delay: 2,
        }),
    ];
    for file in &files {
        for seed in 0..1500 {
            let file = broken(file, seed);
            let size = file.len() as u64;
            let from = seed as f64 % 9.;
            let long = |pieces: Vec<Piece>| pieces.iter().map(Piece::len).sum::<u64>();
            let mut bytes = Cursor::new(&file);
            if let Ok(Some(plan)) = mp4::plan(&mut bytes, size, from, |_| 0) {
                assert!(long(plan.pieces) <= size);
            }
            for jump in [
                webm::jump(&mut bytes, size, from),
                ogg::jump(&mut bytes, size, from),
            ] {
                if let Ok(Some(jump)) = jump {
                    assert!(jump.at <= from && long(jump.pieces) <= size);
                }
            }
        }
    }
}

#[test]
fn boxes_in_boxes_without_end_are_refused() {
    let mut index = Vec::new();
    for _ in 0..200_000 {
        let size = (index.len() as u32 + 8).to_be_bytes();
        index.splice(0..0, [&size[..], b"trak"].concat());
        if index.len() > 40_000 {
            break;
        }
    }
    let file = [
        made::atom(b"ftyp", &[b"isom"]),
        made::atom(b"mdat", &[&[0; 64]]),
        made::atom(b"moov", &[&index]),
    ]
    .concat();
    assert!(plan(&file, 0., 0).is_none() && plan(&file, 5., 0).is_none());
}
