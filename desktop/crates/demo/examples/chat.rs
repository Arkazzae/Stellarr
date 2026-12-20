#![forbid(unsafe_code)]

use std::fs::File;
use std::io::{self, BufWriter, Write};
use stellarr_demo::ChatScene;
use stellarr_ui::paint::Surface;

fn main() -> io::Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "chat.ppm".into());
    let dimension = |index, fallback| {
        std::env::args()
            .nth(index)
            .map_or(Ok(fallback), |v| v.parse::<u32>().map_err(io::Error::other))
    };
    let mut surface = Surface::new(dimension(3, 1280)?, dimension(4, 800)?);
    let mut scene = ChatScene::new(surface.width(), surface.height(), 10_000);
    scene.draw(&mut surface);
    if let Some(delta) = std::env::args().nth(2) {
        let delta = delta.parse::<i64>().map_err(io::Error::other)?;
        scene.scroll_and_draw(&mut surface, delta);
    }
    let mut file = BufWriter::new(File::create(path)?);
    writeln!(file, "P6\n{} {}\n255", surface.width(), surface.height())?;
    for rgba in surface.pixels().as_chunks::<4>().0 {
        file.write_all(&rgba[..3])?;
    }
    file.flush()
}
