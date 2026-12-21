use super::*;

pub(in crate::chat_ops) fn info(rows: &mut Vec<Choice>, text: &str, w: u32) {
    let width = w.saturating_sub(92).clamp(120, 450);
    for line in wrap(text, 15, width) {
        rows.push((line.into(), Pick::Info));
    }
}
