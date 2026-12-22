//! `isJumbo`: a message of one to three emoji and nothing else is drawn
//! large. "🎉🎉" is a cheer, not a sentence.
use super::*;
use unicode_segmentation::UnicodeSegmentation;

/// `.msg-body.jumbo`: 40 px.
pub(crate) const SIZE: u32 = 40;
/// `line-height: 1.25`, in 1/64 px.
pub(crate) const LEADING: u32 = 50 << 6;
/// At most this many emoji make a cheer.
const MOST: usize = 3;

/// `Extended_Pictographic` from Unicode's emoji data.
const PICTOGRAPHIC: &[(u32, u32)] = &[
    (0xA9, 0xA9),
    (0xAE, 0xAE),
    (0x203C, 0x203C),
    (0x2049, 0x2049),
    (0x2122, 0x2122),
    (0x2139, 0x2139),
    (0x2194, 0x2199),
    (0x21A9, 0x21AA),
    (0x231A, 0x231B),
    (0x2328, 0x2328),
    (0x2388, 0x2388),
    (0x23CF, 0x23CF),
    (0x23E9, 0x23F3),
    (0x23F8, 0x23FA),
    (0x24C2, 0x24C2),
    (0x25AA, 0x25AB),
    (0x25B6, 0x25B6),
    (0x25C0, 0x25C0),
    (0x25FB, 0x25FE),
    (0x2600, 0x2605),
    (0x2607, 0x2612),
    (0x2614, 0x2685),
    (0x2690, 0x2705),
    (0x2708, 0x2712),
    (0x2714, 0x2714),
    (0x2716, 0x2716),
    (0x271D, 0x271D),
    (0x2721, 0x2721),
    (0x2728, 0x2728),
    (0x2733, 0x2734),
    (0x2744, 0x2744),
    (0x2747, 0x2747),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2763, 0x2767),
    (0x2795, 0x2797),
    (0x27A1, 0x27A1),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2934, 0x2935),
    (0x2B05, 0x2B07),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x3030, 0x3030),
    (0x303D, 0x303D),
    (0x3297, 0x3297),
    (0x3299, 0x3299),
    (0x1F000, 0x1F0FF),
    (0x1F10D, 0x1F10F),
    (0x1F12F, 0x1F12F),
    (0x1F16C, 0x1F171),
    (0x1F17E, 0x1F17F),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F1AD, 0x1F1E5),
    (0x1F201, 0x1F20F),
    (0x1F21A, 0x1F21A),
    (0x1F22F, 0x1F22F),
    (0x1F232, 0x1F23A),
    (0x1F23C, 0x1F23F),
    (0x1F249, 0x1F3FA),
    (0x1F400, 0x1F53D),
    (0x1F546, 0x1F64F),
    (0x1F680, 0x1F6FF),
    (0x1F774, 0x1F77F),
    (0x1F7D5, 0x1F7FF),
    (0x1F80C, 0x1F80F),
    (0x1F848, 0x1F84F),
    (0x1F85A, 0x1F85F),
    (0x1F888, 0x1F88F),
    (0x1F8AE, 0x1F8FF),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1FAFF),
    (0x1FC00, 0x1FFFD),
];
/// `Emoji_Component`: keycap bases, joiners, selectors, skin tones,
/// regional indicators, hair and tags.
const COMPONENT: &[(u32, u32)] = &[
    (0x23, 0x23),
    (0x2A, 0x2A),
    (0x30, 0x39),
    (0x200D, 0x200D),
    (0x20E3, 0x20E3),
    (0xFE0F, 0xFE0F),
    (0x1F1E6, 0x1F1FF),
    (0x1F3FB, 0x1F3FF),
    (0x1F9B0, 0x1F9B3),
    (0xE0020, 0xE007F),
];

fn within(table: &[(u32, u32)], c: char) -> bool {
    let c = u32::from(c);
    table
        .binary_search_by(|&(lo, hi)| {
            if hi < c {
                std::cmp::Ordering::Less
            } else if lo > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// A character an emoji may start with, a flag's letters included.
pub(crate) fn pictographic(c: char) -> bool {
    within(PICTOGRAPHIC, c) || ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}
/// `EMOJI_ONLY`: space, pictographs and their components, nothing else.
fn emoji_only(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_whitespace() || within(PICTOGRAPHIC, c) || within(COMPONENT, c))
}
/// The emoji in `text`, counted as the reader sees them.
fn count(text: &str) -> usize {
    text.graphemes(true)
        .filter(|g| !g.chars().all(char::is_whitespace))
        .count()
}

/// Whether `text` with `custom` server emoji beside it is a cheer.
pub(crate) fn cheer(text: &str, custom: usize) -> bool {
    emoji_only(text) && (1..=MOST).contains(&(count(text) + custom))
}

impl Row {
    /// One text part and nothing else, made of one to three emoji or server
    /// emoji (`isJumbo`). The edited mark is not part of the text and keeps
    /// its own size.
    pub(crate) fn jumbo(&self) -> bool {
        let more =
            |m: &std::sync::Arc<stellarr_client::Message>| !m.embeds.is_empty() || m.poll.is_some();
        if !self.files().is_empty() || self.wire().is_some_and(more) {
            return false;
        }
        match &self.rich {
            Some(rich) => rich.cheer(),
            None => cheer(&self.body, 0),
        }
    }
}

#[cfg(test)]
mod rules {
    use super::cheer;

    #[test]
    fn one_to_three_emoji_and_only_emoji_are_a_cheer() {
        for yes in ["🎉", "🎉🎉", "👍🏽 ❤️ 😂", "🇵🇱", "👨‍👩‍👧‍👦👍", "123", "#️⃣", " 🔥 "]
        {
            assert!(cheer(yes, 0), "{yes:?}");
        }
        for no in ["", "   ", "🎉🎉🎉🎉", "hej 🎉", "🎉!", "ok", "😂a"] {
            assert!(!cheer(no, 0), "{no:?}");
        }
        assert!(cheer("🎉", 2));
        assert!(!cheer("🎉", 3));
        assert!(cheer("", 1));
    }
}
