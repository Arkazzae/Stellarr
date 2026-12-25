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
    if std::env::var_os("STELLARR_UNICODE").is_some() {
        use stellarr_demo::{Event, Key};
        scene.avatar_url("Stefan Król".into(), "demo".into());
        let mut avatar = Surface::new(40, 40);
        stellarr_ui::icons::welcome(&mut avatar, stellarr_ui::paint::Rect::new(0, 0, 40, 40));
        scene.image("demo".into(), 40, 40, avatar.pixels().to_vec());
        let (x, y) = (surface.width() as i32 / 2, surface.height() as i32 - 50);
        for event in [
            Event::Move(x, y),
            Event::Down,
            Event::Up,
            Event::Text("**Dobry wieczór!** 🌙  こんばんは  ·  Добрий вечір!".into()),
            Event::Key(Key::Enter),
            Event::Text("Spotkajmy się o 20:30 🌌\n東京  ·  Київ  ·  Αθήνα".into()),
        ] {
            scene.event(event, 0);
        }
    }
    if std::env::var_os("STELLARR_VOICE_PREVIEW").is_some() {
        let mut controller = stellarr_client::voice::fixture();
        controller.select(Some(0));
        scene.me_id("Stefan Król".into());
        scene.voice = Some(controller);
        scene.voice_update(stellarr_client::voice::Update::Connected(1));
    }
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
