//! The places a page gives people's cameras (`cameraTile.mount` in the SDK).
//! The host page lays them out as the web's host does and says where they
//! are; the app draws the pictures there itself, over the page's.
use super::*;

/// As many places as the media host keeps for a page.
const MOST: usize = 16;
/// The longest request that names that many.
pub(super) const LONGEST: usize = 4096;
pub(super) const START: &str = r#"{"kind":"tiles""#;

/// One place for a person's camera.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub user: String,
    /// Its left, top, right and bottom edges, as parts of the page's box.
    pub edges: [f32; 4],
}

/// `{"kind":"tiles","tiles":[{"user":…,"box":[x,y,width,height]}],"view":[width,height]}`,
/// with the page's own box as `view`. All of the places there are now. None
/// reaches past the page's box, whatever the page says.
pub(super) fn asked(body: &Value) -> Option<Local> {
    let numbers = |value: &Value| -> Option<Vec<f64>> {
        value.as_array()?.iter().map(Value::as_f64).collect()
    };
    let view = numbers(&body["view"])?;
    let [width, height] = view[..] else {
        return None;
    };
    let tiles = body["tiles"].as_array()?;
    if width <= 0.0 || height <= 0.0 || tiles.len() > MOST {
        return None;
    }
    let tile = |tile: &Value| {
        let user = tile["user"].as_str()?.to_owned();
        let place = numbers(&tile["box"])?;
        let [x, y, w, h] = place[..] else {
            return None;
        };
        let part = |at: f64, of: f64| (at / of).clamp(0.0, 1.0) as f32;
        let edges = [
            part(x, width),
            part(y, height),
            part(x + w, width),
            part(y + h, height),
        ];
        Some(Tile { user, edges })
    };
    let tiles: Option<Vec<Tile>> = tiles.iter().map(tile).collect();
    let mut tiles = tiles?;
    tiles.retain(|t| t.edges[0] < t.edges[2] && t.edges[1] < t.edges[3]);
    Some(Local::Tiles(tiles))
}

#[test]
fn a_pages_camera_places_stay_inside_its_box() {
    let tiles = |tiles: Value, view: Value| {
        local(&json!({"kind":"tiles","tiles":tiles,"view":view}).to_string())
    };
    let at = |user: &str, place: [f64; 4]| json!({"user":user,"box":place});
    let tile = |user: &str, edges: [f32; 4]| Tile {
        user: user.into(),
        edges,
    };
    let view = json!([800, 400]);
    assert_eq!(
        tiles(
            json!([
                at("a", [200.0, 100.0, 400.0, 100.0]),
                at("a", [0.0, 0.0, 800.0, 400.0])
            ]),
            view.clone()
        ),
        Some(Local::Tiles(vec![
            tile("a", [0.25, 0.25, 0.75, 0.5]),
            tile("a", [0.0, 0.0, 1.0, 1.0])
        ]))
    );
    // Cut at the box, and left out beside it.
    let past = json!([
        at("a", [-100.0, -5000.0, 500.0, 6000.0]),
        at("b", [900.0, 0.0, 100.0, 100.0]),
        at("c", [10.0, 10.0, -5.0, 20.0])
    ]);
    assert_eq!(
        tiles(past, view.clone()),
        Some(Local::Tiles(vec![tile("a", [0.0, 0.0, 0.5, 1.0])]))
    );
    assert_eq!(tiles(json!([]), view.clone()), Some(Local::Tiles(vec![])));
    // As many as the media host keeps fit, each with the longest id.
    let id = "f".repeat(64);
    let many = |n: usize| {
        let place = at(&id, [1234.56, 1234.56, 1234.56, 1234.56]);
        tiles(Value::Array(vec![place; n]), json!([3840, 2160]))
    };
    assert!(matches!(many(MOST), Some(Local::Tiles(t)) if t.len() == MOST));
    assert_eq!(many(MOST + 1), None);
    for (wrong, view) in [
        (json!([at("a", [0.0, 0.0, 1.0, 1.0])]), json!([0, 400])),
        (json!([at("a", [0.0, 0.0, 1.0, 1.0])]), json!([800])),
        (json!([{"user":"a","box":[0, 0, 1]}]), json!([800, 400])),
        (json!([{"user":7,"box":[0, 0, 1, 1]}]), json!([800, 400])),
        (json!({}), json!([800, 400])),
    ] {
        assert_eq!(tiles(wrong, view), None);
    }
}
