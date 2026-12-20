use super::*;
const LIMIT: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    pub revision: u64,
    pub answers: Vec<usize>,
    pub score: usize,
    pub best: usize,
    pub total: usize,
    pub prompt: String,
    pub choices: Vec<String>,
    pub players: Vec<String>,
    pub host: bool,
    pub warning: Option<&'static str>,
}
impl Board {
    pub fn finished(&self) -> bool {
        self.answers.len() == self.total
    }
    pub(super) fn apply(&self, input: Input) -> Option<Vec<usize>> {
        match input {
            Input::Answer(rev, index)
                if rev == self.revision && !self.finished() && index < self.choices.len() =>
            {
                let mut next = self.answers.clone();
                next.push(index);
                Some(next)
            }
            Input::Restart(rev) if rev == self.revision && self.finished() => Some(vec![]),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Quiz {
    schema: u8,
    questions: Vec<Question>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    prompt: String,
    choices: Vec<String>,
    correct: usize,
}

fn asset_key<'a>(origin: &str, src: &'a str) -> ResultWire<&'a str> {
    let key = src
        .strip_prefix(origin)
        .and_then(|s| s.strip_prefix("/_activity/"))
        .and_then(|s| s.strip_suffix("/index.html"))
        .ok_or("Quiz wymaga plików w domenie serwera.")?;
    if uuid::Uuid::parse_str(key).is_ok_and(|id| id.to_string() == key) {
        Ok(key)
    } else {
        Err(INVALID)
    }
}

impl Quiz {
    pub(super) async fn load(room: &Room, launch: &Value, install: &str) -> ResultWire<Self> {
        let api = &room.host.api;
        let origin = &api.origin;
        #[cfg(test)]
        let origin = if origin.starts_with("http://127.0.0.1:") {
            "https://chat.test"
        } else {
            origin.as_str()
        };
        let key = asset_key(origin, launch["src"].as_str().ok_or(INVALID)?)?;
        let access = launch["access"]
            .as_str()
            .filter(|s| valid_id(s))
            .ok_or(INVALID)?;
        let index: Value = read(
            api.session(
                api.client
                    .get(format!("{}/files/{install}", room.host.base)),
            )
            .header("X-Stellarr-Access", access),
        )
        .await?;
        let digest = launch["digest"].as_str().ok_or(INVALID)?;
        if digest.len() != 64
            || !digest.bytes().all(|c| c.is_ascii_hexdigit())
            || index["digest"] != digest
        {
            return Err(CHANGED);
        }
        let size = index["files"]
            .as_array()
            .and_then(|files| files.iter().find(|f| f["path"] == "quiz.json"))
            .and_then(|f| f["bytes"].as_u64())
            .filter(|s| (1..=LIMIT as u64).contains(s))
            .ok_or(UNSUPPORTED)? as usize;
        // Never follow the launch URL. Rebuild the one allowed path on our
        // authenticated origin, with redirects disabled and without session cookies.
        let mut response = checked(
            api.client
                .get(format!("{}/_activity/{key}/quiz.json", api.origin)),
        )
        .await?;
        let mut bytes = Vec::with_capacity(size);
        while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
            if bytes.len() + chunk.len() > size {
                return Err(INVALID);
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() != size {
            return Err(INVALID);
        }
        Self::parse(&bytes)
    }
    fn parse(bytes: &[u8]) -> ResultWire<Self> {
        let quiz: Self = serde_json::from_slice(bytes).map_err(|_| UNSUPPORTED)?;
        let text = |s: &str, max| {
            !s.trim().is_empty()
                && s.len() <= max
                && !s.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
        };
        if quiz.schema != 1
            || !(1..=64).contains(&quiz.questions.len())
            || quiz.questions.iter().any(|q| {
                !text(&q.prompt, 300)
                    || !(2..=6).contains(&q.choices.len())
                    || q.correct >= q.choices.len()
                    || q.choices
                        .iter()
                        .enumerate()
                        .any(|(i, c)| !text(c, 60) || q.choices[..i].contains(c))
            })
        {
            return Err(UNSUPPORTED);
        }
        Ok(quiz)
    }
    pub(super) fn board(&self, v: &Value, host: bool, best: usize) -> ResultWire<Board> {
        let change = v["changes"]
            .as_array()
            .and_then(|a| a.last())
            .ok_or(INVALID)?;
        let answers: Vec<usize> =
            serde_json::from_value(change["state"]["answers"].clone()).map_err(|_| INVALID)?;
        if answers.len() > self.questions.len()
            || answers
                .iter()
                .zip(&self.questions)
                .any(|(a, q)| *a >= q.choices.len())
        {
            return Err(INVALID);
        }
        let score = answers
            .iter()
            .zip(&self.questions)
            .filter(|(a, q)| **a == q.correct)
            .count();
        let current = self.questions.get(answers.len());
        let players = v["participants"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .filter(|p| p["connected"] == true)
            .filter_map(|p| p["name"].as_str().map(str::to_owned))
            .collect();
        Ok(Board {
            revision: change["revision"].as_u64().ok_or(INVALID)?,
            answers,
            score,
            best,
            total: self.questions.len(),
            prompt: current.map(|q| q.prompt.clone()).unwrap_or_default(),
            choices: current.map(|q| q.choices.clone()).unwrap_or_default(),
            players,
            host,
            warning: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_redirects_unscoped_assets_and_invalid_quizzes() {
        let origin = "https://chat.test";
        let key = crate::new_message_id();
        let src = format!("{origin}/_activity/{key}/index.html");
        assert_eq!(asset_key(origin, &src), Ok(key.as_str()));
        for bad in [
            src.replace("chat.test", "chat.test.evil"),
            src.replace(&key, ".."),
            src.replace(&key, "%2F"),
            format!("{src}?q"),
            src.replace("index.html", "a/index.html"),
        ] {
            assert!(asset_key(origin, &bad).is_err());
        }
        for bad in [
            json!({"schema":1,"questions":[]}),
            json!({"schema":2,"questions":[{"prompt":"q","choices":["a","b"],"correct":0}]}),
            json!({"schema":1,"questions":[{"prompt":"q","choices":["a","a"],"correct":1}]}),
            json!({"schema":1,"questions":[{"prompt":"q","choices":["a","b"],"correct":2}]}),
            json!({"schema":1,"questions":[{"prompt":"q","choices":["a","b"],"correct":0,"url":"https://evil.test"}]}),
        ] {
            assert!(Quiz::parse(bad.to_string().as_bytes()).is_err());
        }
    }
    #[test]
    fn optimistic_answers_and_malformed_room_data() {
        let quiz = Quiz::parse(include_bytes!(
            "../../../../../examples/activities/orbita/quiz.json"
        ))
        .unwrap();
        let room = |answers: Value| json!({"changes":[{"revision":7,"state":{"answers":answers}}],"participants":[]});
        let board = quiz.board(&room(json!([1])), true, 0).unwrap();
        assert_eq!(board.apply(Input::Answer(6, 1)), None);
        assert_eq!(board.apply(Input::Answer(7, 42)), None);
        assert_eq!(board.apply(Input::Answer(7, 0)), Some(vec![1, 0]));
        assert_eq!(board.score, 1);
        assert!(quiz.board(&room(json!([99])), true, 0).is_err());
    }
}
