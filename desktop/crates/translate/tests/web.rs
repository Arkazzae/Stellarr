//! The app's translations beside the web's. `node tools/bake-translate.mjs`
//! recorded what the web client's own worker and engine make of the made-up
//! messages in `messages/`, and here the app translates the same ones. It
//! recorded as well which language the web finds in them.
//!
//! The translations need the models, which are not in the repository. With the
//! folder they are in, which `node tools/bake-translate.mjs --models DIR` lays
//! out:
//!
//! ```sh
//! STELLARR_TRANSLATION=DIR cargo test --release -p stellarr-translate --test web -- --ignored --nocapture
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use stellarr_translate::{Language, Translator, detect};

/// The app cuts a sentence of more words in two and the web's engine does
/// not, so such a message need not come out the same.
const LONG: usize = 90;

/// Counts what is allocated, which says the same on every system.
struct Counted;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes on to the system's allocator as it came.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), Relaxed) + layout.size();
        MOST.fetch_max(now, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(memory, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counted = Counted;

fn megabytes(bytes: usize) -> f64 {
    bytes as f64 / 1e6
}

fn messages(name: &str) -> Vec<String> {
    let file = Path::new("tests/messages").join(name);
    let text = std::fs::read_to_string(file).unwrap();
    // The files end their lines with \r\n when Git on Windows is set to.
    text.lines().map(unescaped).collect()
}

/// A message as it was before it went on one line: `\n` is a line's end and
/// `\\` a backslash.
fn unescaped(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line.chars();
    while let Some(c) = rest.next() {
        out.push(match c {
            '\\' => match rest.next() {
                Some('n') | None => '\n',
                Some(c) => c,
            },
            c => c,
        });
    }
    out
}

/// The app tells the languages apart as the web does, in every message.
#[test]
fn languages_are_found_as_on_the_web() {
    let found = messages("languages.txt");
    assert_eq!(found.len(), 3);
    for (name, web) in ["pl", "en", "other"].into_iter().zip(&found) {
        let texts = messages(&format!("{name}.txt"));
        assert_eq!(texts.len(), web.len(), "{name}");
        for (text, web) in texts.iter().zip(web.chars()) {
            let app = match detect(text) {
                Some(Language::Polish) => 'p',
                Some(Language::English) => 'e',
                None => '-',
            };
            assert_eq!(app, web, "{text}");
        }
    }
    // One is hardly ever taken for the other: only "No problem", which are
    // two Polish words as well.
    assert!(!found[0].contains('e') && found[1].matches('p').count() == 1);
}

fn is_long(text: &str) -> bool {
    let mut sentences = text.split(['.', '!', '?', '\n']);
    sentences.any(|sentence| sentence.split_whitespace().count() > LONG)
}

fn check(models: &Path, from: &str, to: &str) {
    let pair = format!("{from}{to}");
    let file = |name: &str| std::fs::read(models.join(&pair).join(name)).unwrap();
    let before = NOW.load(Relaxed);
    let begun = Instant::now();
    let translator = Translator::new(
        file(&format!("model.{pair}.intgemm.alphas.bin")),
        &file(&format!("lex.50.50.{pair}.s2t.bin")),
        &file(&format!("vocab.{pair}.spm")),
    )
    .unwrap();
    let loaded = begun.elapsed();
    let kept = NOW.load(Relaxed) - before;
    MOST.store(NOW.load(Relaxed), Relaxed);

    let (texts, web) = (
        messages(&format!("{from}.txt")),
        messages(&format!("{from}-{to}.txt")),
    );
    assert_eq!(texts.len(), web.len());
    let (mut same, mut long) = (0, 0);
    let mut times = Vec::new();
    for (text, web) in texts.iter().zip(&web) {
        let begun = Instant::now();
        let app = translator.translate(text);
        times.push((text.split_whitespace().count(), begun.elapsed()));
        if app == *web {
            same += 1;
            continue;
        }
        long += usize::from(is_long(text));
        println!("text: {text:?}\n web: {web:?}\n app: {app:?}\n");
    }
    let most = MOST.load(Relaxed) - before - kept;

    let words: usize = times.iter().map(|(words, _)| words).sum();
    let all: Duration = times.iter().map(|(_, time)| time).sum();
    let mut sentence: Vec<_> = times
        .iter()
        .filter(|(words, _)| (13..=17).contains(words))
        .collect();
    sentence.sort_by_key(|(_, time)| *time);
    println!(
        "{from} to {to}: {same} of {} as on the web, {long} with a long sentence not\n\
         read in {loaded:.0?}, {:.1} MB kept, {:.1} MB more at most while translating\n\
         {} messages of about 15 words: {:.1?} in the middle, {:.1?} at most\n\
         {words} words in {all:.1?}, {:.1} ms a word; the longest message, of {} words, {:.0?}\n",
        texts.len(),
        megabytes(kept),
        megabytes(most),
        sentence.len(),
        sentence[sentence.len() / 2].1,
        sentence[sentence.len() - 1].1,
        all.as_secs_f64() * 1e3 / words as f64,
        times.iter().map(|(words, _)| words).max().unwrap(),
        times.iter().map(|(_, time)| time).max().unwrap(),
    );
    assert_eq!(same + long, texts.len(), "others are not as on the web");
}

#[test]
#[ignore = "needs the models, see the top of the file"]
fn messages_come_out_as_on_the_web() {
    let models = std::env::var_os("STELLARR_TRANSLATION").map(PathBuf::from);
    let models = models.expect("STELLARR_TRANSLATION names the folder of the models");
    check(&models, "pl", "en");
    check(&models, "en", "pl");

    let texts = ["pl", "en", "other"].map(|name| messages(&format!("{name}.txt")));
    let texts = texts.concat();
    let begun = Instant::now();
    let told = texts.iter().filter(|text| detect(text).is_some()).count();
    println!(
        "the language of {told} in {} messages told, in {:.1?} each",
        texts.len(),
        begun.elapsed() / texts.len() as u32
    );
}
