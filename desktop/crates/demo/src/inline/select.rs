//! A message's words as text, block by block.
use super::*;

impl Row {
    /// The shown text of each block of the message's words, in order.
    pub(crate) fn blocks(&self) -> impl Iterator<Item = &str> {
        let plain = match &self.rich {
            None if !self.body.is_empty() => Some(self.body.as_str()),
            _ => None,
        };
        let rich = self.rich.iter().flat_map(|rich| &rich.blocks);
        plain.into_iter().chain(rich.map(|block| match block {
            Block::Text(p) => p.words(),
            Block::Code { source, .. } => source.as_str(),
        }))
    }
    /// Whether the message shows any words: one being rewritten and a
    /// picture alone have none.
    pub(crate) fn has_words(&self) -> bool {
        self.edit.is_none() && self.blocks().next().is_some()
    }
}
