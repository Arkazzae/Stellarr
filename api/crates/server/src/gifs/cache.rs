//! What this server remembers of a custom provider's answers, in memory only
//! and kept small: the GIFs it has seen, which the media routes need to know
//! where to fetch from, and the pages of recent searches for a minute.
//!
//! Everything is kept under the provider's generation (its address and when
//! it was saved), so a new provider or a manifest read afresh starts with an
//! empty cache.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::protocol::Gif;

/// The most GIFs remembered.
pub const MOST_GIFS: usize = 1024;
/// The most bytes their addresses and descriptions may take together.
pub const MOST_GIF_BYTES: usize = 1024 * 1024;
/// How long a GIF's addresses are used before the provider is asked again:
/// addresses of pictures can be signed for a while only.
pub const GIF_LIFETIME: Duration = Duration::from_secs(30 * 60);
/// The most pages of searches remembered.
pub const MOST_PAGES: usize = 16;
/// How long a page of a search is answered from memory.
pub const PAGE_LIFETIME: Duration = Duration::from_secs(60);

/// What a page of a search is remembered by.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PageKey {
    pub q: String,
    pub locale: &'static str,
    pub offset: u64,
    pub limit: u64,
}

/// One GIF of a page, as a member is told of it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Whether the provider gave a still, which `/still` then answers: the
    /// clients show it to people who asked for reduced motion.
    pub has_still: bool,
}

impl Item {
    pub fn of(gif: &Gif) -> Item {
        Item {
            id: gif.id.clone(),
            alt: gif.alt.clone(),
            width: gif.width,
            height: gif.height,
            has_still: gif.address(super::protocol::Rendition::Still).is_some(),
        }
    }
}

/// A page of a search, as a member is told of it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageAnswer {
    pub items: Vec<Item>,
    pub offset: u64,
    pub total: u64,
}

struct Remembered {
    gif: Gif,
    stored: Instant,
    used: u64,
}

#[derive(Default)]
pub struct Cache {
    generation: String,
    gifs: HashMap<String, Remembered>,
    gif_bytes: usize,
    pages: HashMap<PageKey, (Instant, Arc<PageAnswer>)>,
    tick: u64,
}

impl Cache {
    /// Forgets everything when the provider is not the one it was kept for.
    fn follow(&mut self, generation: &str) {
        if self.generation != generation {
            self.generation = generation.to_string();
            self.gifs.clear();
            self.gif_bytes = 0;
            self.pages.clear();
        }
    }

    pub fn gif(&mut self, generation: &str, id: &str, now: Instant) -> Option<Gif> {
        self.follow(generation);
        self.tick += 1;
        let fresh = self
            .gifs
            .get(id)
            .is_some_and(|kept| now.saturating_duration_since(kept.stored) < GIF_LIFETIME);
        if !fresh {
            self.forget(id);
            return None;
        }
        let kept = self.gifs.get_mut(id)?;
        kept.used = self.tick;
        Some(kept.gif.clone())
    }

    fn forget(&mut self, id: &str) {
        if let Some(gone) = self.gifs.remove(id) {
            self.gif_bytes -= gone.gif.size();
        }
    }

    pub fn remember(&mut self, generation: &str, gif: Gif, now: Instant) {
        self.follow(generation);
        self.tick += 1;
        self.forget(&gif.id);
        let size = gif.size();
        // The least recently used go first, until the new one fits.
        while !self.gifs.is_empty()
            && (self.gifs.len() >= MOST_GIFS || self.gif_bytes + size > MOST_GIF_BYTES)
        {
            let oldest = self
                .gifs
                .iter()
                .min_by_key(|(_, kept)| kept.used)
                .map(|(id, _)| id.clone());
            match oldest {
                Some(id) => self.forget(&id),
                None => break,
            }
        }
        self.gif_bytes += size;
        self.gifs.insert(
            gif.id.clone(),
            Remembered {
                gif,
                stored: now,
                used: self.tick,
            },
        );
    }

    pub fn page(&mut self, generation: &str, key: &PageKey, now: Instant) -> Option<Arc<PageAnswer>> {
        self.follow(generation);
        match self.pages.get(key) {
            Some((stored, page)) if now.saturating_duration_since(*stored) < PAGE_LIFETIME => {
                Some(Arc::clone(page))
            }
            Some(_) => {
                self.pages.remove(key);
                None
            }
            None => None,
        }
    }

    pub fn remember_page(&mut self, generation: &str, key: PageKey, page: Arc<PageAnswer>, now: Instant) {
        self.follow(generation);
        self.pages
            .retain(|_, (stored, _)| now.saturating_duration_since(*stored) < PAGE_LIFETIME);
        if self.pages.len() >= MOST_PAGES {
            let oldest = self
                .pages
                .iter()
                .min_by_key(|(_, (stored, _))| *stored)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                self.pages.remove(&oldest);
            }
        }
        self.pages.insert(key, (now, page));
    }

    #[cfg(test)]
    fn sizes(&self) -> (usize, usize, usize) {
        (self.gifs.len(), self.gif_bytes, self.pages.len())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::gifs::protocol::{Manifest, Origin};

    fn gif(id: &str, alt_len: usize) -> Gif {
        let origin = Origin::new(
            "https://gifs.example.com",
            &Manifest {
                name: "x".into(),
                link: "https://gifs.example.com/{id}".into(),
                media_hosts: vec![],
                attribution: None,
            },
        )
        .unwrap();
        origin
            .read_gif(&json!({"id": id, "alt": "a".repeat(alt_len), "width": 1, "height": 1,
                "preview": {"url": "https://gifs.example.com/p"}, "full": {"url": "https://gifs.example.com/f"}}))
            .unwrap()
    }

    #[test]
    fn the_gifs_kept_are_bounded_in_number_and_the_least_used_go_first() {
        let mut cache = Cache::default();
        let now = Instant::now();
        for n in 0..MOST_GIFS + 10 {
            cache.remember("g", gif(&format!("id{n}"), 1), now);
            // The first is used all along and stays.
            assert!(cache.gif("g", "id0", now).is_some(), "{n}");
        }
        let (count, bytes, _) = cache.sizes();
        assert_eq!(count, MOST_GIFS);
        assert!(bytes <= MOST_GIF_BYTES);
        assert!(cache.gif("g", "id1", now).is_none());
        assert!(cache.gif("g", &format!("id{}", MOST_GIFS + 9), now).is_some());
        // And in bytes.
        let mut cache = Cache::default();
        for n in 0..10_000 {
            cache.remember("g", gif(&format!("id{n}"), 300), now);
        }
        assert!(cache.sizes().1 <= MOST_GIF_BYTES);
    }

    #[test]
    fn a_new_generation_or_age_forgets_and_pages_are_bounded() {
        let mut cache = Cache::default();
        let now = Instant::now();
        cache.remember("one", gif("a", 1), now);
        assert!(cache.gif("one", "a", now).is_some());
        assert!(cache.gif("one", "a", now + GIF_LIFETIME).is_none());
        cache.remember("one", gif("a", 1), now);
        assert!(cache.gif("two", "a", now).is_none());

        let page = Arc::new(PageAnswer { items: vec![], offset: 0, total: 0 });
        let key = |n: u64| PageKey { q: "cat".into(), locale: "en", offset: n, limit: 24 };
        for n in 0..40 {
            cache.remember_page("two", key(n), Arc::clone(&page), now);
        }
        assert_eq!(cache.sizes().2, MOST_PAGES);
        assert!(cache.page("two", &key(39), now).is_some());
        assert!(cache.page("two", &key(39), now + PAGE_LIFETIME).is_none());
    }
}
