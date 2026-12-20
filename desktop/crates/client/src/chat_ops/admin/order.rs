//! Submit the full visible order. The server preserves hidden channels in their slots.
use super::*;
use std::{collections::HashSet, sync::Arc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub rooms: Vec<Room>,
    pub sections: Vec<access::Section>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub seen: Arc<Layout>,
    pub index: usize,
    pub target: Target,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Up,
    Down,
    Beside { other: usize, after: bool },
    SectionBeside { other: usize, after: bool },
    Section(Option<String>),
}
impl Layout {
    pub fn neighbor(&self, index: usize, up: bool) -> Option<usize> {
        let room = self.rooms.get(index)?;
        let same = |i: &usize| self.rooms[*i].section_id == room.section_id;
        if up {
            (0..index).rev().find(same)
        } else {
            ((index + 1)..self.rooms.len()).find(same)
        }
    }
    fn body(&self, change: Change) -> ResultWire<Value> {
        if self != change.seen.as_ref() {
            return Err("Lista kanałów zmieniła się. Sprawdź ponownie kolejność.");
        }
        let index = change.index;
        if let Target::SectionBeside { other, after } = change.target {
            let mut ids: Vec<_> = self.sections.iter().map(|s| &s.id).collect();
            move_beside(&mut ids, index, other, after)?;
            return Ok(json!({"sectionIds":ids}));
        }
        let room = self.rooms.get(index).ok_or(INVALID)?;
        let mut ids: Vec<_> = self.rooms.iter().map(|r| &r.id).collect();
        let mut body = json!({});
        match change.target {
            Target::Section(section) => {
                if room.section_id == section
                    || section
                        .as_ref()
                        .is_some_and(|id| !self.sections.iter().any(|s| &s.id == id))
                {
                    return Err(INVALID);
                }
                let moved = ids.remove(index);
                let last = self.rooms.iter().rposition(|r| r.section_id == section);
                let after = last
                    .map(|n| n + usize::from(n < index))
                    .unwrap_or(ids.len());
                ids.insert(after, moved);
                body["move"] = json!({"channelId":room.id,"sectionId":section});
            }
            Target::Beside { other, after } => {
                let dest = self.rooms.get(other).ok_or(INVALID)?;
                if room.kind != dest.kind {
                    return Err(INVALID);
                }
                move_beside(&mut ids, index, other, after)?;
                if room.section_id != dest.section_id {
                    body["move"] = json!({"channelId":room.id,"sectionId":dest.section_id});
                }
            }
            direction => {
                ids.swap(
                    index,
                    self.neighbor(index, direction == Target::Up)
                        .ok_or(INVALID)?,
                );
            }
        }
        body["channelIds"] = json!(ids);
        Ok(body)
    }
}
fn move_beside<T>(ids: &mut Vec<T>, from: usize, to: usize, after: bool) -> ResultWire<()> {
    if from == to || from >= ids.len() || to >= ids.len() {
        return Err(INVALID);
    }
    let moved = ids.remove(from);
    ids.insert(to - usize::from(from < to) + usize::from(after), moved);
    Ok(())
}

pub(crate) fn navigation(data: &crate::http::Bootstrap) -> Arc<Layout> {
    let rooms = data
        .channels
        .iter()
        .map(|r| Room {
            id: r.channel.id.clone(),
            name: r.channel.name.clone(),
            topic: r.topic.clone(),
            section_id: r.section.clone(),
            user_limit: r.user_limit,
            kind: r.kind.clone(),
        })
        .collect();
    let sections = data
        .sections
        .iter()
        .map(|s| access::Section {
            id: s.id.clone(),
            name: s.name.clone(),
        })
        .collect();
    Arc::new(Layout { rooms, sections })
}

async fn load(api: &Api, scope: &Scope) -> ResultWire<Arc<Layout>> {
    let m = access::menu(api, scope).await?;
    let mut ids = HashSet::new();
    if !m.sections.iter().all(|s| ids.insert(&s.id))
        || !m
            .channels
            .iter()
            .all(|c| ids.insert(&c.id) && c.section_id.as_deref().is_none_or(valid_id))
    {
        return Err(INVALID);
    }
    Ok(Arc::new(Layout {
        rooms: m.channels,
        sections: m.sections,
    }))
}
pub(super) async fn execute(
    api: &Api,
    scope: &Scope,
    change: Option<Change>,
) -> ResultWire<Arc<Layout>> {
    let current = load(api, scope).await?;
    let Some(change) = change else {
        return Ok(current);
    };
    let list = if matches!(change.target, Target::SectionBeside { .. }) {
        "sections"
    } else {
        "channels"
    };
    let body = current.body(change)?;
    checked(
        api.session(
            api.client
                .put(format!("{}/api/admin/{list}/order", api.origin)),
        )
        .json(&body),
    )
    .await?;
    load(api, scope).await
}

#[test]
fn shift_within_section_and_reject_stale_layout() {
    let rooms = ["a", "b", "c", "d"].map(|id| Room {
        id: id.into(),
        section_id: (id == "b" || id == "d").then(|| "s".into()),
        name: id.into(),
        topic: String::new(),
        user_limit: 0,
        kind: "text".into(),
    });
    let mut layout = Layout {
        rooms: rooms.to_vec(),
        sections: vec![access::Section {
            id: "s".into(),
            name: "S".into(),
        }],
    };
    let seen = Arc::new(layout.clone());
    let change = |target| Change {
        seen: seen.clone(),
        index: 0,
        target,
    };
    assert_eq!(
        layout.body(change(Target::Down)).unwrap(),
        json!({"channelIds":["c","b","a","d"]})
    );
    assert!(layout.body(change(Target::Up)).is_err());
    assert!(
        layout
            .body(change(Target::Section(Some("unknown".into()))))
            .is_err()
    );
    assert_eq!(
        layout
            .body(change(Target::Section(Some("s".into()))))
            .unwrap()["channelIds"],
        json!(["b", "c", "d", "a"])
    );
    assert_eq!(
        layout
            .body(change(Target::Beside {
                other: 2,
                after: true
            }))
            .unwrap()["channelIds"],
        json!(["b", "c", "a", "d"])
    );
    assert!(
        layout
            .body(change(Target::Beside {
                other: 0,
                after: true
            }))
            .is_err()
    );
    layout.rooms[1].section_id = None;
    assert!(layout.body(change(Target::Down)).is_err());
}
