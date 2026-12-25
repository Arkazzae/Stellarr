use super::*;
pub use stellarr_cache::{Integration, Marker};

#[derive(Debug, Deserialize)]
pub struct Card {
    pub id: String,
    pub name: String,
    pub kind: Integration,
    pub active: bool,
    pub slug: Option<String>,
    pub operator: Option<Operator>,
    /// On the reader's server it answers its name and replies to it.
    #[serde(default)]
    pub mentions: bool,
    /// It reads a channel's recent messages there once it is called.
    #[serde(default, rename = "readsHistory")]
    pub reads_history: bool,
    /// The reader can write to it in private.
    #[serde(default)]
    pub direct: bool,
}
#[derive(Debug, Deserialize)]
pub struct Operator {
    pub name: String,
    pub url: String,
}

fn source<'a>(cache: &'a Cache, id: &str) -> ResultWire<(&'a str, Integration)> {
    let m = cache.get(id).ok_or(INVALID)?;
    if m.channel_id != cache.scope().channel_id || !valid_id(&m.author.id) {
        return Err(INVALID);
    }
    Ok((&m.author.id, m.integration.as_ref().ok_or(INVALID)?.kind))
}

pub(super) async fn load(api: &Api, cache: &Cache, id: &str) -> ResultWire<ResultView> {
    let (author, kind) = source(cache, id)?;
    card(api, author, kind).await
}
pub(super) async fn of_bot(api: &Api, author: &str) -> ResultWire<ResultView> {
    if !valid_id(author) {
        return Err(INVALID);
    }
    card(api, author, Integration::Bot).await
}
async fn card(api: &Api, author: &str, kind: Integration) -> ResultWire<ResultView> {
    let url = format!("{}/api/integrations/{author}", api.origin);
    let card: Card = read(api.session(api.client.get(url))).await?;
    if card.id != author
        || card.kind != kind
        || card.name.len() > 1024
        || card.slug.as_ref().is_some_and(|s| s.len() > 256)
        || card
            .operator
            .as_ref()
            .is_some_and(|s| s.name.len() > 1024 || s.url.len() > 2048)
    {
        return Err(INVALID);
    }
    Ok(ResultView::Integration(Box::new(card)))
}

#[test]
fn card_lookup_requires_a_marked_message_in_the_selected_channel() {
    let mut cache = Cache::new(
        stellarr_cache::Scope {
            origin: "https://example.test".into(),
            user_id: "me".into(),
            server_id: "server".into(),
            channel_id: "room".into(),
        },
        20,
    );
    let mut post = Message {
        id: "post".into(),
        channel_id: "room".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        content: "OK".into(),
        ..Default::default()
    };
    post.author.id = "author".into();
    cache.upsert(post.clone());
    assert!(source(&cache, "post").is_err());
    post.id = "bot".into();
    post.integration = Some(Marker {
        kind: Integration::Bot,
        invoker: None,
        command: None,
    });
    cache.upsert(post.clone());
    assert_eq!(source(&cache, "bot"), Ok(("author", Integration::Bot)));
    post.id = "malformed".into();
    post.author.id = "../other".into();
    cache.upsert(post);
    assert!(source(&cache, "malformed").is_err());
    assert!(source(&cache, "missing").is_err());
}
