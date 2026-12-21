//! Where a carried channel or section can land and how the rest of the rail
//! makes room for it: the web's `lib/drag/geometry.ts`. Everything is in
//! pixels from the top of the rail's content, which scrolling doesn't move.

/// One list as it stands: loose channels of a kind, a section's channels of
/// a kind, or the sections themselves.
#[derive(Default)]
pub(super) struct List {
    /// Each item's top and height, the carried one's included.
    pub items: Vec<(i32, i32)>,
    /// Where an item after the last one would start.
    pub end: i32,
    /// Folded: it takes a drop at its end, unseen, and opens no room for it.
    pub closed: bool,
}
/// The carried item: which list it is in, at which index, and where.
#[derive(Clone, Copy)]
pub(super) struct Carried {
    pub list: usize,
    pub index: usize,
    pub top: i32,
    pub height: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Slot {
    pub list: usize,
    /// Its place in that list, counted without the carried item.
    pub index: usize,
    /// Where it goes in: the rest of the rail from here on moves down.
    pub at: i32,
    /// How far down: the item's height, or nothing in a closed list.
    pub room: i32,
    /// Where the carried item's top lands.
    pub lands: i32,
}

/// Every place in `lists`, in the rail's order. Taking the item out lifts
/// all below it by its height, so a place further down lands that much
/// higher than where it goes in.
pub(super) fn slots(lists: &[List], carried: Carried) -> Vec<Slot> {
    let lands = |at: i32| at - if at > carried.top { carried.height } else { 0 };
    let mut out = vec![];
    for (n, list) in lists.iter().enumerate() {
        let others = list.items.iter().enumerate();
        let others = others.filter(|(i, _)| (n, *i) != (carried.list, carried.index));
        let tops: Vec<_> = others.map(|(_, (top, _))| *top).collect();
        let (first, room) = if list.closed {
            (tops.len(), 0)
        } else {
            (0, carried.height)
        };
        let tops = tops.into_iter().chain([list.end]);
        out.extend(tops.enumerate().skip(first).map(|(index, at)| Slot {
            list: n,
            index,
            at,
            room,
            lands: lands(at),
        }));
    }
    out
}
/// The place that lands nearest `top`; the first wins a tie.
pub(super) fn nearest(slots: &[Slot], top: i32) -> usize {
    let near = slots.iter().enumerate();
    near.min_by_key(|(_, slot)| slot.lands.abs_diff(top))
        .map_or(0, |(i, _)| i)
}
/// How far what starts at `y` moves while the item is over `slot`: up once
/// below where it was taken from, down once below where it goes in.
pub(super) fn shift(y: i32, carried: Carried, slot: Slot) -> i32 {
    let up = y >= carried.top + carried.height;
    let down = y >= slot.at;
    i32::from(down) * slot.room - i32::from(up) * carried.height
}
/// How fast a drag scrolls a list `tall` px high with the pointer `y` px
/// below its top, in pixels a frame: up below zero, nothing outside the
/// bands along its edges.
pub(super) fn edge_speed(y: i32, tall: i32) -> i32 {
    const FASTEST: f32 = 14.;
    let band = (tall as f32 * 0.2).min(72.);
    if band <= 0. {
        return 0;
    }
    let above = (band - y as f32) / band;
    let below = (y as f32 - (tall as f32 - band)) / band;
    let speed = below.clamp(0., 1.) - above.clamp(0., 1.);
    if speed == 0. {
        return 0;
    }
    (speed.abs() * FASTEST).round().max(1.) as i32 * speed.signum() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three rows, a folded list of two, then one row, 32 px each, under
    /// captions of 26 px.
    fn lists() -> Vec<List> {
        let row = |top| (top, 32);
        vec![
            List {
                items: [26, 58, 90].map(row).to_vec(),
                end: 122,
                closed: false,
            },
            List {
                items: [148, 148].map(row).to_vec(),
                end: 148,
                closed: true,
            },
            List {
                items: vec![row(174)],
                end: 206,
                closed: false,
            },
        ]
    }

    #[test]
    fn a_place_lands_where_the_row_stands_once_dropped() {
        let carried = Carried {
            list: 0,
            index: 1,
            top: 58,
            height: 32,
        };
        let all = slots(&lists(), carried);
        let lands: Vec<_> = all.iter().map(|s| (s.list, s.index, s.lands)).collect();
        assert_eq!(
            lands,
            [
                (0, 0, 26),
                // Where it was taken from.
                (0, 1, 58),
                (0, 2, 90),
                // Under the caption of the folded list, at its end.
                (1, 2, 116),
                (2, 0, 142),
                (2, 1, 174),
            ]
        );
        assert_eq!(nearest(&all, -500), 0);
        assert_eq!(nearest(&all, 73), 1);
        assert_eq!(nearest(&all, 900), 5);

        // At home nothing moves. Carried down, the rows between close up;
        // carried up, they make room. A folded list opens none.
        let moves = |slot: usize| [26, 90, 122, 174].map(|y| shift(y, carried, all[slot]));
        assert_eq!(moves(1), [0, 0, 0, 0]);
        assert_eq!(moves(2), [0, -32, 0, 0]);
        assert_eq!(moves(0), [32, 0, 0, 0]);
        assert_eq!(moves(3), [0, -32, -32, -32]);
        assert_eq!(moves(4), [0, -32, -32, 0]);
    }

    #[test]
    fn the_edges_scroll_faster_the_closer_the_pointer_is() {
        assert_eq!([72, 300, 528].map(|y| edge_speed(y, 600)), [0, 0, 0]);
        assert_eq!(
            [71, 36, 0, -40].map(|y| edge_speed(y, 600)),
            [-1, -7, -14, -14]
        );
        assert_eq!(
            [529, 564, 600, 900].map(|y| edge_speed(y, 600)),
            [1, 7, 14, 14]
        );
        assert_eq!(edge_speed(10, 0), 0);
    }
}
