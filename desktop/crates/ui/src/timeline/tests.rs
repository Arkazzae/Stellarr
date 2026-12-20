use super::*;

#[test]
fn exact_edges_and_partial_rows_across_pages() {
    let mut t = Timeline::new(&[8, 10], 8);
    t.prepend(&[5, 6]);
    t.scroll_to(11);
    assert_eq!(t.visible(), 2..3);
    t.scroll_by(-1);
    assert_eq!(t.visible(), 1..3);
    assert_eq!(t.row_y(1), -5);
    t.prepend(&[7]);
    t.set_height(0, 20);
    assert_eq!(t.row_y(2), -5);
    t.set_height(2, 2);
    assert_eq!(t.row_y(2), -1);
    t.append(&[90]);
    assert_eq!(t.visible(), 2..4);
}

#[test]
fn empty_short_and_large_histories() {
    let mut t = Timeline::new(&[], 0);
    assert!(t.is_empty());
    assert_eq!(t.visible(), 0..0);
    t.append(&[0]);
    assert_eq!(t.height(0), 1);
    assert!(t.visible().is_empty());
    t.set_viewport_height(5);
    assert_eq!(t.offset(), 0);
    assert_eq!(t.visible(), 0..1);
    t.append(&[u32::MAX; 3]);
    let end = 3 * u64::from(u32::MAX) - 4;
    assert_eq!(t.offset(), end);
    t.scroll_by(i64::MIN);
    assert_eq!(t.offset(), 0);
    t.scroll_by(i64::MAX);
    assert_eq!(t.offset(), end);
    t.scroll_to(u64::MAX);
    assert_eq!(t.visible(), 3..4);
    t.set_height(3, 1);
    assert_eq!(t.visible(), 2..4);
    assert_eq!(t.row_y(t.len()), 5);
}

#[test]
fn mixed_updates_match_linear_layout() {
    let mut seed = 41_u32;
    let mut next = |limit| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) % limit
    };
    let mut rows = vec![3, 4, 9];
    let mut viewport = 10;
    let mut t = Timeline::new(&rows, viewport);
    let mut y = 6_u32;
    for _ in 0..1500 {
        let total = rows.iter().sum::<u32>();
        let mut follow = y == total.saturating_sub(viewport);
        let mut clipped = y;
        let mut anchor = 0;
        while anchor < rows.len() && clipped >= rows[anchor] {
            clipped -= rows[anchor];
            anchor += 1;
        }
        let mut requested = None;
        match next(7) {
            0 => {
                let page = [next(40) + 1, next(40) + 1];
                t.prepend(&page);
                anchor += page.len();
                rows.splice(..0, page);
            }
            1 => {
                let height = next(40) + 1;
                t.append(&[height]);
                rows.push(height);
            }
            2 => {
                viewport = next(150);
                t.set_viewport_height(viewport);
            }
            3 => {
                let value = next(total + 100);
                t.scroll_to(value.into());
                requested = Some(value);
            }
            4 => {
                let delta = next(400) as i32 - 200;
                t.scroll_by(delta.into());
                requested = Some(y.saturating_add_signed(delta));
            }
            5 => {
                follow = true;
                t.scroll_to_end();
            }
            _ => {
                let i = next(rows.len() as u32) as usize;
                rows[i] = next(40) + 1;
                t.set_height(i, rows[i]);
            }
        }
        let max = rows.iter().sum::<u32>().saturating_sub(viewport);
        y = requested
            .unwrap_or_else(|| {
                if follow {
                    max
                } else {
                    rows[..anchor].iter().sum::<u32>() + clipped.min(rows[anchor] - 1)
                }
            })
            .min(max);
        assert_eq!(t.offset(), u64::from(y));
        assert_eq!(t.len(), rows.len());
        let mut visible = 0..0;
        let mut top = 0;
        for (i, &h) in rows.iter().enumerate() {
            assert_eq!(t.row_y(i), i64::from(top) - i64::from(y));
            assert_eq!(t.height(i), h);
            if viewport > 0 && top < y + viewport && top + h > y {
                if visible.is_empty() {
                    visible.start = i;
                }
                visible.end = i + 1;
            }
            top += h;
        }
        assert_eq!(t.visible(), visible);
    }
}
