//! The languages a fenced block can be coloured as, after the web's
//! `codeLanguages.ts`: how the words after the backticks pick one, or the
//! code itself where they don't.
use super::*;
use crate::inline::space;

/// A language, by its place in [LANGUAGES].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Language {
    Plain,
    JavaScript,
    TypeScript,
    Jsx,
    Tsx,
    Json,
    Html,
    Css,
    Scss,
    Bash,
    PowerShell,
    Python,
    CSharp,
    C,
    Cpp,
    Java,
    Kotlin,
    Go,
    Rust,
    Swift,
    Ruby,
    Php,
    Sql,
    Yaml,
    Markdown,
    Dockerfile,
    Lua,
}
use Language::*;

struct Entry {
    language: Language,
    label: &'static str,
    /// What a fence can call it, in lower case.
    aliases: &'static str,
    /// Without the dot.
    extensions: &'static str,
}
const fn entry(
    language: Language,
    label: &'static str,
    aliases: &'static str,
    extensions: &'static str,
) -> Entry {
    Entry {
        language,
        label,
        aliases,
        extensions,
    }
}

/// In the order a reader picks from them.
const LANGUAGES: [Entry; 27] = [
    entry(Plain, "Plain text", "text txt plain", ""),
    entry(
        JavaScript,
        "JavaScript",
        "js javascript node mjs cjs",
        "js mjs cjs",
    ),
    entry(TypeScript, "TypeScript", "ts typescript", "ts mts cts"),
    entry(Jsx, "JSX", "jsx", "jsx"),
    entry(Tsx, "TSX", "tsx", "tsx"),
    entry(Json, "JSON", "json jsonc", "json jsonc"),
    entry(
        Html,
        "HTML / XML",
        "html xml svg vue svelte",
        "html htm xml svg vue svelte",
    ),
    entry(Css, "CSS", "css", "css"),
    entry(Scss, "SCSS", "scss sass", "scss sass"),
    entry(
        Bash,
        "Shell / Bash",
        "sh shell bash zsh fish console",
        "sh bash zsh fish",
    ),
    entry(
        PowerShell,
        "PowerShell",
        "ps ps1 powershell",
        "ps1 psm1 psd1",
    ),
    entry(Python, "Python", "py python", "py pyw"),
    entry(CSharp, "C#", "cs csharp dotnet", "cs csx"),
    entry(C, "C", "c", "c h"),
    entry(Cpp, "C++", "cpp c++ cc cplusplus", "cpp cc cxx hpp hh hxx"),
    entry(Java, "Java", "java", "java"),
    entry(Kotlin, "Kotlin", "kt kotlin", "kt kts"),
    entry(Go, "Go", "go golang", "go"),
    entry(Rust, "Rust", "rs rust", "rs"),
    entry(Swift, "Swift", "swift", "swift"),
    entry(Ruby, "Ruby", "rb ruby", "rb rake"),
    entry(Php, "PHP", "php", "php phtml"),
    entry(Sql, "SQL", "sql", "sql"),
    entry(Yaml, "YAML", "yaml yml", "yaml yml"),
    entry(Markdown, "Markdown", "md markdown mdx", "md mdx"),
    entry(Dockerfile, "Dockerfile", "docker dockerfile", ""),
    entry(Lua, "Lua", "lua", "lua"),
];

/// Whether `list`, words with a space between each, has `word`.
pub(super) fn listed(list: &str, word: &str) -> bool {
    !word.is_empty() && list.split(' ').any(|one| one == word)
}

impl Language {
    pub(crate) fn all() -> impl ExactSizeIterator<Item = Self> {
        LANGUAGES.iter().map(|entry| entry.language)
    }
    /// The name a list shows; plain text has one in the reader's language.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Plain => web!("code.plaintext"),
            _ => LANGUAGES[self as usize].label,
        }
    }
    /// What a fence calls it, and a kept draft: the web's id.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Plain => "plaintext",
            JavaScript => "javascript",
            TypeScript => "typescript",
            Jsx => "jsx",
            Tsx => "tsx",
            Json => "json",
            Html => "html",
            Css => "css",
            Scss => "scss",
            Bash => "bash",
            PowerShell => "powershell",
            Python => "python",
            CSharp => "csharp",
            C => "c",
            Cpp => "cpp",
            Java => "java",
            Kotlin => "kotlin",
            Go => "go",
            Rust => "rust",
            Swift => "swift",
            Ruby => "ruby",
            Php => "php",
            Sql => "sql",
            Yaml => "yaml",
            Markdown => "markdown",
            Dockerfile => "dockerfile",
            Lua => "lua",
        }
    }
    /// The language a person or a kept draft names, by its id, its label or
    /// what it is commonly called: `codeLanguageNamed`.
    pub(crate) fn named(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        let mut all = LANGUAGES.iter();
        let alias = all.find(|entry| listed(entry.aliases, &name));
        let alias = alias.map(|entry| entry.language);
        alias.or_else(|| {
            Self::all()
                .find(|language| language.id() == name || language.label().to_lowercase() == name)
        })
    }
    /// The language the words after a fence's backticks name: by one of its
    /// names, as in `ts`, `{.py}` and `language-js`, or by a file, as in
    /// `worker.ts` and `Dockerfile`. Only the first word counts. Without a
    /// name it knows, what `source` looks like.
    pub(crate) fn of(info: &str, source: &str) -> Self {
        let word = info.split(space).find(|word| !word.is_empty());
        let word = word.unwrap_or_default().to_lowercase();
        let mut name = word.as_str();
        if let Some(rest) = name.strip_prefix('{') {
            name = rest.strip_prefix('.').unwrap_or(rest);
        }
        name = name.strip_suffix('}').unwrap_or(name);
        name = name.strip_prefix("language-").unwrap_or(name);
        let by = |names: fn(&Entry) -> &'static str, word: &str| {
            let mut all = LANGUAGES.iter();
            all.find(|entry| listed(names(entry), word))
                .map(|entry| entry.language)
        };
        let file = name.rsplit(['\\', '/']).next().unwrap_or(name);
        let extension = file.rsplit_once('.').map_or("", |(_, end)| end);
        by(|entry| entry.aliases, name)
            .or_else(|| matches!(file, "dockerfile" | "containerfile").then_some(Dockerfile))
            .or_else(|| by(|entry| entry.extensions, extension))
            .unwrap_or_else(|| Self::guess(source))
    }
    /// A careful guess by the code alone. The first look that fits wins:
    /// the shapes that say the most come before the loose ones.
    pub(crate) fn guess<'a>(source: &'a str) -> Self {
        let text = Look(source.trim_matches(space));
        type Fits<'a> = fn(Look<'a>) -> bool;
        let looks: [(Self, Fits<'a>); 15] = [
            (Php, Look::php),
            (Html, Look::html),
            (Bash, Look::bash),
            (Dockerfile, Look::dockerfile),
            (Json, Look::json),
            (Sql, Look::sql),
            (Go, Look::go),
            (Rust, Look::rust),
            (Python, Look::python),
            (CSharp, Look::csharp),
            (TypeScript, Look::typescript),
            (JavaScript, Look::javascript),
            (Yaml, Look::yaml),
            (Css, Look::css),
            (Markdown, Look::markdown),
        ];
        let found = looks.iter().find(|(_, fits)| fits(text));
        found.map_or(Plain, |&(language, _)| language)
    }
}

/// Code someone pasted, as the guesses look at it.
#[derive(Clone, Copy)]
struct Look<'a>(&'a str);

/// `\w`.
pub(super) fn letter(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
/// `text` past the blanks at its start, of which there is at least one.
fn after_blank(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(space);
    (rest.len() < text.len()).then_some(rest)
}
/// `text` past the letters at its start, of which there is at least one.
fn after_word(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(letter);
    (rest.len() < text.len()).then_some(rest)
}

impl<'a> Look<'a> {
    fn starts(self, with: &str) -> bool {
        let head = self.0.as_bytes().get(..with.len());
        head.is_some_and(|head| head.eq_ignore_ascii_case(with.as_bytes()))
    }
    fn ends_line(c: char) -> bool {
        matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
    }
    /// The text from the start of each line on, without its indent and
    /// without the empty ones.
    fn lines(self) -> impl Iterator<Item = &'a str> {
        let mut at = 0;
        self.0
            .split_inclusive(Self::ends_line)
            .filter_map(move |line| {
                let indent = line.len() - line.trim_start_matches(space).len();
                let from = at + indent;
                at += line.len();
                (indent < line.len()).then(|| &self.0[from..])
            })
    }
    /// The text from each word on, with the word.
    fn words(self) -> impl Iterator<Item = (&'a str, &'a str)> {
        let mut rest = self.0;
        std::iter::from_fn(move || {
            let from = rest.find(letter)?;
            let here = &rest[from..];
            rest = here.trim_start_matches(letter);
            Some((&here[..here.len() - rest.len()], here))
        })
    }

    fn php(self) -> bool {
        self.starts("<?php") && !self.0[5..].starts_with(letter)
    }
    fn html(self) -> bool {
        if self.starts("<!doctype") {
            return after_blank(&self.0[9..]).is_some_and(|rest| Look(rest).starts("html"));
        }
        let Some(tag) = self.0.strip_prefix('<') else {
            return false;
        };
        let tag = tag.strip_prefix('/').unwrap_or(tag);
        let end = tag.trim_start_matches(|c| letter(c) || matches!(c, ':' | '-'));
        tag.starts_with(|c: char| c.is_ascii_alphabetic())
            && end.starts_with(|c| space(c) || matches!(c, '>' | '/'))
    }
    fn bash(self) -> bool {
        let mut lines = self.0.split(Self::ends_line);
        lines.any(|line| {
            line.starts_with("#!")
                && Look(line)
                    .words()
                    .any(|(word, _)| listed("sh bash zsh fish", word))
        })
    }
    fn dockerfile(self) -> bool {
        self.lines().any(|line| {
            let end = line.trim_start_matches(letter).len();
            let word = line[..line.len() - end].to_ascii_uppercase();
            listed("FROM RUN COPY ENTRYPOINT CMD WORKDIR", &word)
        })
    }
    fn json(self) -> bool {
        // Read past, so that no copy of the words is made.
        serde_json::from_str::<serde::de::IgnoredAny>(self.0).is_ok()
    }
    fn sql(self) -> bool {
        let mut open = false;
        let mut words = self.words();
        while let Some((word, here)) = words.next() {
            let is = |other: &str| word.eq_ignore_ascii_case(other);
            if open {
                if is("FROM") || is("VALUES") || is("SET") || is("TABLE") {
                    return true;
                }
                continue;
            }
            let then = |next: &str| {
                let rest = after_blank(&here[word.len()..]).map(Look);
                rest.is_some_and(|rest| {
                    rest.starts(next) && !rest.0[next.len()..].starts_with(letter)
                })
            };
            open = is("SELECT") || is("UPDATE");
            if is("INSERT") && then("INTO") || is("CREATE") && then("TABLE") {
                open = true;
                words.next();
            }
        }
        false
    }
    fn go(self) -> bool {
        self.lines().any(|line| {
            let package = line.strip_prefix("package").and_then(after_blank);
            let func = line.strip_prefix("func").and_then(after_blank);
            package.and_then(after_word).is_some()
                || func
                    .and_then(after_word)
                    .is_some_and(|rest| rest.trim_start_matches(space).starts_with('('))
        })
    }
    fn rust(self) -> bool {
        self.words().any(|(word, here)| {
            let next = after_blank(&here[word.len()..]);
            match word {
                "fn" => next
                    .and_then(after_word)
                    .is_some_and(|rest| rest.trim_start_matches(space).starts_with('(')),
                "let" => next
                    .and_then(|rest| rest.strip_prefix("mut"))
                    .is_some_and(|rest| !rest.starts_with(letter)),
                "impl" => next.and_then(after_word).is_some(),
                _ => false,
            }
        })
    }
    /// A `from … import` never gets this far: a line that starts with `from`
    /// passes for a Dockerfile's, on the web too.
    fn python(self) -> bool {
        self.lines().any(|line| {
            let block = line.strip_prefix("def").or(line.strip_prefix("class"));
            let named = block.and_then(after_blank).and_then(after_word);
            named.is_some_and(|rest| {
                let line = rest.split(Self::ends_line).next().unwrap_or_default();
                line.trim_end_matches(space).ends_with(':')
            })
        })
    }
    fn csharp(self) -> bool {
        self.words().any(|(word, here)| {
            let next = after_blank(&here[word.len()..]).unwrap_or_default();
            match word {
                "using" => next
                    .strip_prefix("System")
                    .is_some_and(|rest| rest.starts_with(['.', ';'])),
                "namespace" => {
                    let rest = next.trim_start_matches(|c| letter(c) || c == '.');
                    rest.len() < next.len()
                        && rest.trim_start_matches(space).starts_with([';', '{'])
                }
                _ => false,
            }
        })
    }
    fn typescript(self) -> bool {
        let declares = self.lines().any(|line| {
            let kind = line.strip_prefix("interface").or(line.strip_prefix("type"));
            kind.and_then(after_blank).and_then(after_word).is_some()
        });
        declares
            || self.0.match_indices(':').any(|(i, _)| {
                let rest = self.0[i + 1..].trim_start_matches(space);
                let end = rest.trim_start_matches(letter).len();
                listed("string number boolean", &rest[..rest.len() - end])
            })
    }
    fn javascript(self) -> bool {
        self.0.contains("=>")
            || self.words().any(|(word, here)| {
                listed("const let var function", word)
                    && after_blank(&here[word.len()..]).is_some_and(|rest| {
                        rest.starts_with(|c: char| {
                            c.is_ascii_alphabetic() || matches!(c, '_' | '$')
                        })
                    })
            })
    }
    fn yaml(self) -> bool {
        let mut at = 0;
        self.0.split_inclusive(Self::ends_line).any(|line| {
            let from = at;
            at += line.len();
            let value = line.trim_start_matches(|c| letter(c) || matches!(c, '.' | '-'));
            let key = line.len() - value.len();
            // After one blank at least: a value, which is no `{`, or nothing.
            let Some(value) = self.0[from + key..].strip_prefix(':').filter(|_| key > 0) else {
                return false;
            };
            let mut blanks = value.chars();
            while blanks.next().is_some_and(space) {
                if !blanks.as_str().starts_with(['{', '}']) {
                    return true;
                }
            }
            false
        })
    }
    fn css(self) -> bool {
        let name = |c: char| letter(c) || c == '-';
        // Past the selectors at the start of `at`, and whether there are any.
        let selectors = |mut at: &'a str| {
            let mut some = false;
            loop {
                let bare = at.strip_prefix(['.', '#']).unwrap_or(at);
                let rest = bare.trim_start_matches(name);
                if rest.len() == bare.len() {
                    return (at, some);
                }
                some = true;
                match after_blank(rest) {
                    Some(next) => at = next,
                    None => return (rest, some),
                }
            }
        };
        let mut rest = self.0;
        let block = loop {
            let (at, some) = selectors(rest);
            if let Some(block) = at.strip_prefix('{').filter(|_| some) {
                break block;
            }
            // A line that starts within the selectors ends where they did.
            let Some(end) = at.find(Self::ends_line) else {
                return false;
            };
            rest = at[end..].trim_start_matches(Self::ends_line);
        };
        let mut colons = block.match_indices(':');
        colons.any(|(i, _)| block[..i].trim_end_matches(space).ends_with(name))
    }
    fn markdown(self) -> bool {
        let mut at = 0;
        let mut lines = self.0.split_inclusive(Self::ends_line);
        let heading = lines.any(|line| {
            let from = at;
            at += line.len();
            let marks = line.len() - line.trim_start_matches('#').len();
            (1..=6).contains(&marks)
                && after_blank(&self.0[from + marks..]).is_some_and(|rest| !rest.is_empty())
        });
        heading || self.link()
    }
    /// `[words](address)`.
    fn link(self) -> bool {
        let last = self.0.rfind(')').unwrap_or(0);
        let mut open = None;
        for (i, c) in self.0.char_indices() {
            match c {
                '[' => open = open.or(Some(i)),
                ']' => {
                    let address = i + 2;
                    if open.take().is_some_and(|from| i > from + 1)
                        && self.0[i + 1..].starts_with('(')
                        && address < last
                        && !self.0[address..].starts_with(')')
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_in_the_order_of_the_names() {
        for (i, language) in Language::all().enumerate() {
            assert_eq!(language as usize, i);
        }
    }
    #[test]
    fn a_fence_names_its_language_as_on_the_web() {
        for (info, language) in [
            ("ts", TypeScript),
            ("  RUST ignored words", Rust),
            ("{.py}", Python),
            ("{js}", JavaScript),
            ("language-js", JavaScript),
            ("c++", Cpp),
            ("src/worker.ts", TypeScript),
            ("a\\b.PSM1", PowerShell),
            ("deploy/Dockerfile", Dockerfile),
            ("Containerfile", Dockerfile),
            (".rs", Rust),
            ("notes.txt", Plain),
        ] {
            assert_eq!(Language::of(info, ""), language, "{info}");
        }
        // The list's own name for plain text is none a fence knows.
        for info in ["nieznany", "plaintext"] {
            assert_eq!(Language::of(info, "fn main() {}"), Rust);
        }
        assert_eq!(Language::of("text", "fn main() {}"), Plain);
        assert_eq!(Language::of("", "zwykłe słowa"), Plain);
    }
    #[test]
    fn code_without_a_name_is_known_by_its_look() {
        for (source, language) in [
            ("<?PHP echo 1;", Php),
            ("<?phpx", Plain),
            ("<!DOCTYPE  html>", Html),
            ("<my-tag attr>", Html),
            ("</p>", Html),
            ("<3 kocham", Plain),
            ("#!/usr/bin/env zsh\necho hej", Bash),
            ("#!/usr/bin/push", Plain),
            ("\n  from node:20\n", Dockerfile),
            ("{\"a\": [1, 2]}", Json),
            ("12", Json),
            ("select a, b from t", Sql),
            ("select a, b\nfrom t", Dockerfile),
            ("insert  into t values (1)", Sql),
            ("insert here from t", Plain),
            ("package main", Go),
            ("  func add (a int) {}", Go),
            ("pub fn main() {}", Rust),
            ("let mut x = 1;", Rust),
            ("let mutable = 1;", JavaScript),
            ("def f(x):\n  return x", Python),
            ("class A:", Python),
            ("using System;\n", CSharp),
            ("namespace A.B\n{", CSharp),
            ("type Name = 1", TypeScript),
            ("f(a: number)", TypeScript),
            ("f(a: numbers)", Plain),
            ("xs.map(x => x)", JavaScript),
            ("name: Ada\nage: 3", Yaml),
            ("name:\n  - a", Yaml),
            ("name: {", Plain),
            (".card h1 {\n  color: red;\n}", Css),
            ("a b c\nd {} e: 1", Css),
            (".card { }", Plain),
            ("## Tytuł", Markdown),
            ("#hasztag", Plain),
            ("zobacz [to](tam)", Markdown),
            ("[](tam) [to]()", Plain),
        ] {
            assert_eq!(Language::guess(source), language, "{source}");
        }
    }
    #[test]
    fn a_long_paste_is_looked_at_once() {
        // Each of these made a search start again from every letter.
        for piece in ["[", "a ", "\n", ".a\n", "a:{", "func ", "\"\\", "[a]( "] {
            let begun = std::time::Instant::now();
            Language::guess(&piece.repeat(300_000 / piece.len()));
            assert!(begun.elapsed().as_secs() < 5, "{piece:?}");
        }
    }
}
