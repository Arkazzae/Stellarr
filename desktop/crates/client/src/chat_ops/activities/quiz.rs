//! The quiz kind: a file of questions in the package, answers kept in the
//! shared room state, and each person's best score in their progress.
use super::*;
const LIMIT: usize = 64 * 1024;

/// A move in the quiz, made against the revision it was shown at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Answer(u64, usize),
    Restart(u64),
}
/// The quiz's own rule for a declaration: it is listed as a quiz.
pub(super) fn fits(entry: &Entry) -> bool {
    entry
        .categories
        .as_ref()
        .is_some_and(|c| c.iter().any(|k| k == "quiz"))
}

/// The quiz's own state: the round, the score and the current question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Board {
    pub revision: u64,
    pub answers: Vec<usize>,
    pub score: usize,
    pub best: usize,
    pub total: usize,
    pub prompt: String,
    pub choices: Vec<String>,
}
impl Board {
    pub fn finished(&self) -> bool {
        self.answers.len() == self.total
    }
    pub(super) fn apply(&self, input: Move) -> Option<Vec<usize>> {
        match input {
            Move::Answer(rev, index)
                if rev == self.revision && !self.finished() && index < self.choices.len() =>
            {
                let mut next = self.answers.clone();
                next.push(index);
                Some(next)
            }
            Move::Restart(rev) if rev == self.revision && self.finished() => Some(vec![]),
            _ => None,
        }
    }
}

/// A running quiz: its questions, what it shows, and a write it still owes.
pub(super) struct Run {
    quiz: Quiz,
    pub(super) board: Board,
    sequence: u64,
    /// A write whose answer was lost; sent again with the same sequence.
    pending: Option<Value>,
}
impl Run {
    pub(super) async fn load(room: &Room) -> ResultWire<Self> {
        Ok(Self {
            quiz: Quiz::load(room).await?,
            board: Board::default(),
            sequence: 0,
            pending: None,
        })
    }
    pub(super) fn initial() -> Value {
        json!({"answers":[]})
    }
    pub(super) async fn opened(&mut self, room: &Room, opened: &Value) -> ResultWire<()> {
        if opened["authority"] != "shared" {
            return Err(UNSUPPORTED);
        }
        let best = best_score(&room.act(json!({"op":"loadProgress"})).await?)?;
        self.board = self.quiz.board(opened, best)?;
        Ok(())
    }
    pub(super) fn play(&mut self, input: Move) -> Option<&'static str> {
        if self.pending.is_some() {
            return None;
        }
        self.sequence += 1;
        let Some(answers) = self.board.apply(input) else {
            return Some("Pytanie już się zmieniło.");
        };
        self.pending = Some(json!({
            "op": "write", "sequence": self.sequence,
            "expected": self.board.revision, "patch": {"answers": answers}
        }));
        None
    }
    pub(super) async fn flush(&mut self, room: &Room) -> ResultWire<Option<&'static str>> {
        let Some(action) = self.pending.clone() else {
            return Ok(None);
        };
        let written = room.act(action).await?;
        self.pending = None;
        Ok((written["conflict"] == true).then_some("Ktoś odpowiedział wcześniej."))
    }
    pub(super) async fn read(
        &mut self,
        room: &Room,
        read: &Value,
    ) -> ResultWire<(bool, Option<&'static str>)> {
        let mut next = self.quiz.board(read, self.board.best)?;
        let mut warning = None;
        if next.finished() && next.revision != self.board.revision {
            match save(room, next.score).await {
                Ok(best) => next.best = best,
                Err(_) => warning = Some("Nie zapisano rekordu."),
            }
        }
        let changed = self.board != next;
        self.board = next;
        Ok((changed, warning))
    }
    pub(super) async fn reload(&mut self, room: &Room) -> ResultWire<()> {
        self.quiz = Quiz::load(room).await?;
        Ok(())
    }
}
async fn save(room: &Room, score: usize) -> ResultWire<usize> {
    let save = room.act(json!({"op":"loadProgress"})).await?;
    let best = best_score(&save)?;
    if score <= best {
        return Ok(best);
    }
    room.act(json!({"op":"saveProgress","expected":save["revision"],"data":{"quizBest":score}}))
        .await?;
    Ok(score)
}
fn best_score(save: &Value) -> ResultWire<usize> {
    if save["revision"].as_u64().is_none() {
        return Err(INVALID);
    }
    if save["data"].is_null() {
        return Ok(0);
    }
    if save["data"].as_object().is_none_or(|o| o.len() != 1) {
        return Err(UNSUPPORTED);
    }
    save["data"]["quizBest"]
        .as_u64()
        .filter(|v| *v <= 64)
        .map(|v| v as usize)
        .ok_or(UNSUPPORTED)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Quiz {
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
    async fn load(room: &Room) -> ResultWire<Self> {
        let launch = &room.launch;
        let install = launch["install"].as_str().ok_or(INVALID)?;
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
    fn board(&self, v: &Value, best: usize) -> ResultWire<Board> {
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
        Ok(Board {
            revision: change["revision"].as_u64().ok_or(INVALID)?,
            answers,
            score,
            best,
            total: self.questions.len(),
            prompt: current.map(|q| q.prompt.clone()).unwrap_or_default(),
            choices: current.map(|q| q.choices.clone()).unwrap_or_default(),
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
        let board = quiz.board(&room(json!([1])), 0).unwrap();
        assert_eq!(board.apply(Move::Answer(6, 1)), None);
        assert_eq!(board.apply(Move::Answer(7, 42)), None);
        assert_eq!(board.apply(Move::Answer(7, 0)), Some(vec![1, 0]));
        assert_eq!(board.score, 1);
        assert!(quiz.board(&room(json!([99])), 0).is_err());
    }
}
