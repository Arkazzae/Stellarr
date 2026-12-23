//! The files of the two models, as `artifacts/manifest.json` pins them. A
//! file that a server gives out under one of these names is taken only when
//! it is this very file.

use std::sync::LazyLock;

use crate::Language;

/// The model that translates from one language into the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pair {
    PolishToEnglish,
    EnglishToPolish,
}

impl Pair {
    pub const ALL: [Self; 2] = [Self::PolishToEnglish, Self::EnglishToPolish];

    pub fn from(language: Language) -> Self {
        match language {
            Language::Polish => Self::PolishToEnglish,
            Language::English => Self::EnglishToPolish,
        }
    }
    /// The model itself, its list of words and its vocabulary, in the order
    /// [`Translator::new`](crate::Translator::new) takes them.
    pub fn files(self) -> &'static [File; 3] {
        &FILES[self as usize]
    }
}

/// One file of a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct File {
    /// Its path under a server's `/bergamot-models/`.
    pub path: &'static str,
    pub size: u64,
    /// Its SHA-256 in small hexadecimal letters.
    pub sha256: &'static str,
}

static FILES: LazyLock<[[File; 3]; 2]> = LazyLock::new(|| {
    let find = |start: &str| {
        let lines = include_str!("tables/models.txt").lines();
        let mut lines = lines.filter_map(|line| {
            let mut parts = line.split(' ');
            Some(File {
                path: parts.next()?,
                size: parts.next()?.parse().ok()?,
                sha256: parts.next()?,
            })
        });
        lines.find(|file| file.path.starts_with(start))
    };
    Pair::ALL.map(|pair| {
        let folder = match pair {
            Pair::PolishToEnglish => "plen",
            Pair::EnglishToPolish => "enpl",
        };
        ["model", "lex", "vocab"].map(|kind| {
            find(&format!("{folder}/{kind}.")).expect("tables/models.txt has every file")
        })
    })
});

#[test]
fn every_file_is_pinned() {
    for (pair, folder) in Pair::ALL.into_iter().zip(["plen", "enpl"]) {
        let files = pair.files();
        assert_eq!(
            files[0].path,
            format!("{folder}/model.{folder}.intgemm.alphas.bin")
        );
        assert_eq!(
            files[1].path,
            format!("{folder}/lex.50.50.{folder}.s2t.bin")
        );
        assert_eq!(files[2].path, format!("{folder}/vocab.{folder}.spm"));
        for file in files {
            assert!((500_000..40_000_000).contains(&file.size), "{file:?}");
            let hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
            assert!(file.sha256.len() == 64 && file.sha256.bytes().all(hex));
        }
    }
    assert_eq!(Pair::from(Language::English), Pair::EnglishToPolish);
}
