//! What an overlay drew last, for its way out: once it is closed the scene
//! no longer has what it showed, but it still has to fade.
use super::record::Recorder;
use super::{Behind, Color, Command, Layer, Rect, SPRITE_ROWS, SPRITE_SIDE, Surface, Video};
use std::hash::Hash;
use std::ops::Range;

/// The part of a frame one overlay drew.
pub(super) struct Mark {
    key: u64,
    commands: Range<usize>,
    layers: Range<usize>,
}

impl Mark {
    /// Whether it ends before the frame's command `from`.
    pub(super) fn before(&self, from: usize) -> bool {
        self.commands.end <= from
    }
}

/// A frame that marked something, until the next one is over.
#[derive(Default)]
pub(super) struct Last {
    commands: Vec<Command>,
    layers: Vec<Layer>,
    images: Vec<u8>,
    videos: Vec<Video>,
    behinds: Vec<Behind>,
    marks: Vec<Mark>,
    epoch: Epoch,
}

/// Where masks and kept pictures lie holds as long as this stays the same.
type Epoch = (u64, u64);

/// An overlay's commands apart from their frame. Its places, layers and
/// sprites count from its own start.
pub(crate) struct Print {
    commands: Vec<Command>,
    layers: Vec<Layer>,
    sprites: Vec<u8>,
    videos: Vec<Video>,
    behinds: Vec<Behind>,
    epoch: Epoch,
}

/// The pixels of the frame's own sprites a command reads, if it does.
fn own_sprite(command: &Command) -> Option<Range<usize>> {
    let source = command.picture.filter(|_| command.radius > 0)?;
    let start = source.y as usize * SPRITE_SIDE as usize + source.x as usize;
    let size = source.width as usize * source.height as usize;
    (source.y < SPRITE_ROWS as i32).then(|| start..start + size)
}

/// Copies the sprites the last commands read from `from` to the end of
/// `to`, and has them read there; one without room is left out.
fn bring(commands: &mut [Command], from: &[u8], to: &mut Vec<u8>) -> usize {
    let mut refused = 0;
    for command in commands {
        let Some(pixels) = own_sprite(command) else {
            continue;
        };
        let bytes = &from[4 * pixels.start..4 * pixels.end];
        if to.len() + bytes.len() > 4 * (SPRITE_SIDE * SPRITE_ROWS) as usize {
            command.picture = None;
            command.color = Color::default();
            refused += 1;
            continue;
        }
        let at = to.len() / 4;
        let side = SPRITE_SIDE as usize;
        let source = command.picture.unwrap_or_default();
        command.picture = Some(Rect::new(
            (at % side) as i32,
            (at / side) as i32,
            source.width,
            source.height,
        ));
        to.extend_from_slice(bytes);
    }
    refused
}

impl Recorder {
    fn epoch(&self) -> Epoch {
        (self.packed, self.kept.emptied)
    }

    /// Puts the frame aside if something in it may be asked for again, and
    /// leaves its lists to be cleared.
    pub(super) fn put_aside(&mut self) {
        if self.marks.is_empty() {
            if !self.last.marks.is_empty() {
                self.last = Last::default();
            }
            return;
        }
        self.last.epoch = self.epoch();
        let last = &mut self.last;
        std::mem::swap(&mut self.commands, &mut last.commands);
        std::mem::swap(&mut self.layers, &mut last.layers);
        std::mem::swap(&mut self.images, &mut last.images);
        std::mem::swap(&mut self.videos, &mut last.videos);
        std::mem::swap(&mut self.behinds, &mut last.behinds);
        std::mem::swap(&mut self.marks, &mut last.marks);
        self.marks.clear();
    }

    /// What `key` drew in the last frame.
    fn print(&self, key: u64) -> Option<Print> {
        let last = &self.last;
        let mark = last.marks.iter().rfind(|m| m.key == key)?;
        if last.epoch != self.epoch() {
            return None;
        }
        let from = mark.commands.start;
        let mut commands = last.commands[mark.commands.clone()].to_vec();
        let mut sprites = Vec::new();
        bring(&mut commands, &last.images, &mut sprites);
        // The groups around it are not a part of it.
        let within = |group: Option<usize>| {
            let own = group.filter(|w| mark.layers.contains(w));
            own.map(|w| w - mark.layers.start)
        };
        let layers = last.layers[mark.layers.clone()].iter().map(|l| Layer {
            commands: l.commands.start - from..l.commands.end - from,
            within: within(l.within),
            ..l.clone()
        });
        let videos = last.videos.iter();
        let videos = videos.filter(|v| mark.commands.contains(&v.command));
        let behinds = last.behinds.iter();
        let behinds = behinds.filter(|b| mark.commands.contains(&b.command));
        Some(Print {
            layers: layers.collect(),
            videos: videos
                .map(|v| Video {
                    command: v.command - from,
                    ..v.clone()
                })
                .collect(),
            behinds: behinds
                .map(|b| Behind {
                    command: b.command - from,
                    within: within(b.within),
                    ..b.clone()
                })
                .collect(),
            commands,
            sprites,
            epoch: last.epoch,
        })
    }

    /// Draws `print` once more, on a target with pixels in `bounds`.
    fn replay(&mut self, print: &Print, bounds: Rect) {
        if print.epoch != self.epoch() {
            return;
        }
        let (from, under) = (self.commands.len(), self.layers.len());
        self.commands.extend_from_slice(&print.commands);
        let commands = &mut self.commands[from..];
        self.refused += bring(commands, &print.sprites, &mut self.images);
        self.layers.extend(print.layers.iter().map(|l| Layer {
            commands: from + l.commands.start..from + l.commands.end,
            within: l.within.map(|w| under + w),
            ..l.clone()
        }));
        self.videos.extend(print.videos.iter().map(|v| Video {
            command: from + v.command,
            ..v.clone()
        }));
        let sprites = self.images.len();
        self.behinds.extend(print.behinds.iter().map(|b| {
            let command = from + b.command;
            let b = Behind {
                command,
                sprites,
                ..b.clone()
            };
            match b.within {
                Some(w) => Behind {
                    within: Some(under + w),
                    ..b
                },
                None => b.resting(bounds),
            }
        }));
    }
}

impl Surface {
    /// An overlay that has an exit, by its picture: `draw` while it is
    /// `open`, and once it is closed what `draw` drew last, for as long as
    /// it is asked for every frame. The scene closes its state at once and
    /// keeps nothing. Fade it with a group around it, and see
    /// [Surface::linger] for how long. The clip around it must not get
    /// narrower meanwhile: what was drawn is not cut again.
    ///
    /// A picture that is lost, when the display's scale changes just then,
    /// is not drawn again; nor is it without a recorder or a clock.
    pub fn again(&mut self, name: &str, id: impl Hash, open: bool, draw: impl FnOnce(&mut Self)) {
        let key = crate::motion::key(name, ("again", id));
        if open {
            let from = |rec: &Recorder| (rec.commands.len(), rec.layers.len());
            let start = self.recording.as_deref().map(from);
            draw(self);
            if let Some(rec) = self.recording.as_deref_mut()
                && let Some((commands, layers)) = start
                && commands < rec.commands.len()
                && self.motion.now().is_some()
            {
                rec.marks.push(Mark {
                    key,
                    commands: commands..rec.commands.len(),
                    layers: layers..rec.layers.len(),
                });
            }
        } else if let Some(rec) = self.recording.as_deref_mut()
            && let Some(print) = self.motion.print(key, || rec.print(key))
        {
            rec.leaving |= print.epoch == rec.epoch();
            // In a group that does not show there is nothing to draw on.
            if self.clip.width > 0 && self.clip.height > 0 {
                rec.replay(&print, self.bounds);
            }
        }
    }
}

#[cfg(test)]
mod tests;
