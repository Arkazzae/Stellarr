//! Colours for code, after the web's `codeTokenizer.ts` and `codeSyntax.ts`:
//! small on purpose. A wrong language colours the wrong word, and the code
//! itself is never changed.
use super::languages::{Language, letter};
use crate::inline::space;
use std::ops::Range;

/// What a coloured part of code is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Keyword,
    Text,
    Comment,
    Number,
    Type,
    Function,
}

/// The words and marks of a language. Lists have a space between words.
#[derive(Clone, Copy, Default)]
struct Syntax {
    keywords: &'static [&'static str],
    /// Types and the library's own names, which look alike.
    types: &'static [&'static str],
    /// Where a comment to the end of its line starts.
    lines: &'static [&'static str],
    /// Where one starts and ends that may go over lines.
    blocks: &'static [(&'static str, &'static str)],
    backticks: bool,
    triple: bool,
    /// `name:` at the start of an entry.
    properties: bool,
    any_case: bool,
}
const NONE: Syntax = Syntax {
    keywords: &[],
    types: &[],
    lines: &[],
    blocks: &[],
    backticks: false,
    triple: false,
    properties: false,
    any_case: false,
};
/// `//` and `/* */`.
const SLASHES: Syntax = Syntax {
    lines: &["//"],
    blocks: &[("/*", "*/")],
    ..NONE
};
const JS_WORDS: &str = "as async await break case catch class const constructor continue debugger \
    default delete do else export extends false finally for from function get if \
    import in instanceof let new null of return set static super switch this \
    throw true try typeof undefined var void while with yield";
const TS_WORDS: &str = "abstract any boolean declare enum implements infer interface keyof module \
    namespace never number object override private protected public readonly \
    satisfies string symbol type unknown";
const C_WORDS: &str = "alignas alignof auto break case const continue default do else enum extern \
    for goto if inline register restrict return sizeof static struct switch \
    typedef union volatile while";
const C_TYPES: &str = "bool char double float int int8_t int16_t int32_t int64_t long short signed \
    size_t uint8_t uint16_t uint32_t uint64_t unsigned void wchar_t";
const JS_TYPES: &str = "Array BigInt Date Error Map Math Number Object Promise RegExp Set String \
    Symbol WeakMap WeakSet";
const JS_NAMES: &str = "console document fetch globalThis JSON process require setInterval \
    setTimeout window";
const TS_TYPES: &str = "Array BigInt Date Error Map Math Number Object Promise Record RegExp Set \
    String Symbol WeakMap WeakSet";
const TS_NAMES: &str = "console document fetch globalThis JSON process require setInterval \
    setTimeout window";
const SCSS_WORDS: &str = "and as at-root content debug each else error extend for forward from \
    function if import include mixin not or return use warn while";
const BASH_WORDS: &str = "case do done elif else esac export fi for function if in local readonly \
    return select then time until while";
const BASH_NAMES: &str = "alias cd echo eval exec exit printf pwd read set shift source test trap type \
    unset";
const POWER_SHELL_WORDS: &str = "begin break catch class continue data do dynamicparam else elseif end enum \
    exit filter finally for foreach from function if in param process return \
    switch throw trap try until using while";
const POWER_SHELL_NAMES: &str = "ForEach-Object Get-ChildItem Get-Content Join-Path New-Item Select-Object \
    Set-Content Where-Object Write-Host";
const PYTHON_WORDS: &str = "and as assert async await break case class continue def del elif else except \
    False finally for from global if import in is lambda match None nonlocal not \
    or pass raise return True try while with yield";
const PYTHON_TYPES: &str = "bool bytes dict float frozenset int list object set str tuple type";
const CSHARP_WORDS: &str = "abstract as async await base break case catch checked class const continue \
    default delegate do else enum event explicit extern false finally fixed for \
    foreach from get goto if implicit in init interface internal is lock \
    namespace new null operator out override params partial private protected \
    public readonly record ref required return sealed set sizeof stackalloc \
    static struct switch this throw true try typeof unchecked unsafe using \
    virtual void volatile when where while yield";
const CSHARP_TYPES: &str = "bool byte char decimal double dynamic float int long nint nulong object \
    sbyte short string uint ulong ushort var";
const CSHARP_NAMES: &str = "Console DateTime Dictionary Enumerable Guid List Math String Task";
const C_NAMES: &str = "calloc fclose fopen fprintf free malloc memcpy printf realloc scanf stderr \
    stdin stdout strlen";
const CPP_WORDS: &str = "alignas alignof and and_eq asm bitand bitor catch class compl concept \
    consteval constexpr constinit const_cast co_await co_return co_yield \
    decltype delete dynamic_cast explicit export false friend mutable namespace \
    new noexcept not not_eq nullptr operator or or_eq private protected public \
    reinterpret_cast requires static_assert static_cast template this \
    thread_local throw true try typeid typename using virtual xor xor_eq";
const JAVA_WORDS: &str = "abstract assert break case catch class const continue default do else enum \
    extends false final finally for goto if implements import instanceof \
    interface native new null package private protected public return static \
    strictfp super switch synchronized this throw throws transient true try void \
    volatile while";
const JAVA_TYPES: &str = "Boolean Byte Character Class Double Exception Float Integer Long Object \
    Short String System Throwable Void";
const JAVA_NAMES: &str = "ArrayList Arrays Collections HashMap List Map Math Optional Set Stream";
const KOTLIN_WORDS: &str = "as break by catch class companion const constructor continue crossinline \
    data do else enum expect external false field file finally for fun get if \
    import in infix init inline inner interface internal is lateinit noinline \
    null object open operator out override package private protected public \
    receiver reified return sealed set super suspend tailrec this throw true try \
    typealias typeof val var vararg when where while";
const KOTLIN_TYPES: &str = "Any Boolean Byte Char Double Float Int Long Nothing Short String Unit";
const GO_WORDS: &str = "break case chan const continue default defer else fallthrough for func go \
    goto if import interface map package range return select struct switch type \
    var";
const GO_TYPES: &str = "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 \
    int64 rune string uint uint8 uint16 uint32 uint64 uintptr";
const GO_NAMES: &str = "append cap close complex copy delete imag len make new panic print println \
    real recover";
const RUST_WORDS: &str = "as async await break const continue crate dyn else enum extern false fn for \
    if impl in let loop match mod move mut pub ref return self Self static \
    struct super trait true type unsafe use where while";
const RUST_TYPES: &str = "bool char f32 f64 i8 i16 i32 i64 i128 isize str String u8 u16 u32 u64 u128 \
    usize Vec";
const RUST_NAMES: &str = "Box Err None Ok Option Result Some drop format panic print println vec";
const SWIFT_WORDS: &str = "as associatedtype break case catch class continue convenience default defer \
    deinit didSet do dynamic else enum extension fallthrough false fileprivate \
    final for func get guard if import in indirect infix init inout internal is \
    lazy let mutating nil nonmutating open operator optional override precedence \
    private protocol public repeat required rethrows return self Self set some \
    static struct subscript super switch throw throws true try typealias unowned \
    var weak where while willSet";
const SWIFT_TYPES: &str = "Any Array Bool Character Dictionary Double Error Float Int Never Optional \
    Set String UInt Void";
const RUBY_WORDS: &str = "BEGIN END alias and begin break case class def defined do else elsif end \
    ensure false for if in module next nil not or redo rescue retry return self \
    super then true undef unless until when while yield";
const RUBY_TYPES: &str = "Array Class Exception FalseClass Float Hash Integer Module NilClass Object \
    Range String Symbol TrueClass";
const RUBY_NAMES: &str = "attr_accessor attr_reader attr_writer puts print raise require";
const PHP_WORDS: &str = "abstract and array as break callable case catch class clone const continue \
    declare default die do echo else elseif empty enddeclare endfor endforeach \
    endif endswitch endwhile eval exit extends final finally fn for foreach \
    function global goto if implements include include_once instanceof insteadof \
    interface isset list match namespace new null or print private protected \
    public readonly require require_once return static switch throw trait true \
    try unset use var while xor yield";
const PHP_TYPES: &str = "bool boolean double float int integer iterable mixed object resource string \
    void";
const PHP_NAMES: &str = "count explode implode in_array json_decode json_encode print_r strlen \
    var_dump";
const SQL_WORDS: &str = "add all alter and any as asc backup between by case check column constraint \
    create database default delete desc distinct drop exec exists foreign from \
    full group having in index inner insert into is join key left like limit not \
    null or order outer primary procedure right rownum select set table top \
    truncate union unique update values view where with";
const SQL_TYPES: &str = "bigint binary bit blob boolean char date datetime decimal float int integer \
    json money numeric real serial text time timestamp uuid varchar";
const SQL_NAMES: &str = "avg cast coalesce concat count current_date current_timestamp lower max min \
    now round sum upper";
const DOCKERFILE_WORDS: &str = "ADD ARG CMD COPY ENTRYPOINT ENV EXPOSE FROM HEALTHCHECK LABEL MAINTAINER \
    ONBUILD RUN SHELL STOPSIGNAL USER VOLUME WORKDIR";
const LUA_WORDS: &str = "and break do else elseif end false for function goto if in local nil not or \
    repeat return then true until while";
const LUA_NAMES: &str = "assert collectgarbage dofile error getmetatable ipairs load loadfile next \
    pairs pcall print rawequal rawget rawlen rawset require select setmetatable \
    tonumber tostring type xpcall";

/// The words of a [Syntax] in the order of their first letters, and what else
/// its coloured parts begin with, so that a long text is read quickly.
struct Words {
    all: Vec<(&'static str, Kind)>,
    marks: Vec<u8>,
    any_case: bool,
}
impl Words {
    fn new(syntax: &Syntax) -> Self {
        let of = |lists: &'static [&'static str], kind| {
            let words = lists.iter().flat_map(|list| list.split(' '));
            words.map(move |word| (word, kind))
        };
        let mut all: Vec<_> = of(syntax.keywords, Kind::Keyword)
            .chain(of(syntax.types, Kind::Type))
            .collect();
        // Stable: a word in both lists stays a keyword.
        all.sort_by_key(|(word, _)| Self::first(word));
        let blocks = syntax.blocks.iter().map(|(open, _)| open);
        let opens = blocks.chain(syntax.lines);
        Self {
            all,
            marks: opens.filter_map(|open| open.bytes().next()).collect(),
            any_case: syntax.any_case,
        }
    }
    fn first(word: &str) -> Option<u8> {
        word.bytes().next().map(|b| b.to_ascii_lowercase())
    }
    fn kind(&self, word: &str) -> Option<Kind> {
        let first = Self::first(word);
        let from = self.all.partition_point(|(w, _)| Self::first(w) < first);
        let mut near = self.all[from..]
            .iter()
            .take_while(|(w, _)| Self::first(w) == first);
        let same = near.find(|(one, _)| match self.any_case {
            true => one.eq_ignore_ascii_case(word),
            false => *one == word,
        });
        same.map(|&(_, kind)| kind)
    }
    /// How far `text` goes on with what no coloured part begins with.
    fn dull(&self, text: &str) -> usize {
        let begins = |b: u8| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'_' | b'$' | b'-' | b'"' | b'\'' | b'`')
                || self.marks.contains(&b)
        };
        let end = text.bytes().position(begins);
        end.unwrap_or(text.len())
    }
}

impl Language {
    /// None for what stays in one colour, and for markup and CSS, which have
    /// scanners of their own.
    fn syntax(self) -> Option<Syntax> {
        Some(match self {
            Self::JavaScript => Syntax {
                keywords: &[JS_WORDS],
                types: &[JS_TYPES, JS_NAMES],
                backticks: true,
                ..SLASHES
            },
            Self::TypeScript => Syntax {
                keywords: &[JS_WORDS, TS_WORDS],
                types: &[TS_TYPES, TS_NAMES],
                backticks: true,
                ..SLASHES
            },
            Self::Jsx => Syntax {
                keywords: &[JS_WORDS],
                types: &[
                    "Array Date Error Map Promise React Set String",
                    "console document fetch JSON window",
                ],
                backticks: true,
                ..SLASHES
            },
            Self::Tsx => Syntax {
                keywords: &[JS_WORDS, TS_WORDS],
                types: &[
                    "Array Date Error Map Promise React Record Set String",
                    "console document fetch JSON window",
                ],
                backticks: true,
                ..SLASHES
            },
            Self::Json => Syntax {
                keywords: &["false null true"],
                properties: true,
                ..NONE
            },
            Self::Scss => Syntax {
                keywords: &[SCSS_WORDS],
                properties: true,
                ..SLASHES
            },
            Self::Bash => Syntax {
                keywords: &[BASH_WORDS],
                types: &[BASH_NAMES],
                lines: &["#"],
                backticks: true,
                ..NONE
            },
            Self::PowerShell => Syntax {
                keywords: &[POWER_SHELL_WORDS],
                types: &[POWER_SHELL_NAMES],
                lines: &["#"],
                blocks: &[("<#", "#>")],
                any_case: true,
                ..NONE
            },
            Self::Python => Syntax {
                keywords: &[PYTHON_WORDS],
                types: &[
                    PYTHON_TYPES,
                    "enumerate len open print range reversed sorted sum zip",
                ],
                lines: &["#"],
                triple: true,
                ..NONE
            },
            Self::CSharp => Syntax {
                keywords: &[CSHARP_WORDS],
                types: &[CSHARP_TYPES, CSHARP_NAMES],
                ..SLASHES
            },
            Self::C => Syntax {
                keywords: &[C_WORDS],
                types: &[C_TYPES, C_NAMES],
                ..SLASHES
            },
            Self::Cpp => Syntax {
                keywords: &[C_WORDS, CPP_WORDS],
                types: &[
                    C_TYPES,
                    "auto nullptr_t std string string_view vector",
                    "cin cerr cout endl make_shared make_unique move printf",
                ],
                ..SLASHES
            },
            Self::Java => Syntax {
                keywords: &[JAVA_WORDS],
                types: &[JAVA_TYPES, JAVA_NAMES],
                ..SLASHES
            },
            Self::Kotlin => Syntax {
                keywords: &[KOTLIN_WORDS],
                types: &[
                    KOTLIN_TYPES,
                    "arrayOf listOf mapOf mutableListOf println setOf",
                ],
                triple: true,
                ..SLASHES
            },
            Self::Go => Syntax {
                keywords: &[GO_WORDS],
                types: &[GO_TYPES, GO_NAMES],
                backticks: true,
                ..SLASHES
            },
            Self::Rust => Syntax {
                keywords: &[RUST_WORDS],
                types: &[RUST_TYPES, RUST_NAMES],
                ..SLASHES
            },
            Self::Swift => Syntax {
                keywords: &[SWIFT_WORDS],
                types: &[
                    SWIFT_TYPES,
                    "assert debugPrint fatalError map print stride zip",
                ],
                triple: true,
                ..SLASHES
            },
            Self::Ruby => Syntax {
                keywords: &[RUBY_WORDS],
                types: &[RUBY_TYPES, RUBY_NAMES],
                lines: &["#"],
                blocks: &[("=begin", "=end")],
                ..NONE
            },
            Self::Php => Syntax {
                keywords: &[PHP_WORDS],
                types: &[PHP_TYPES, PHP_NAMES],
                lines: &["//", "#"],
                blocks: &[("/*", "*/")],
                ..NONE
            },
            Self::Sql => Syntax {
                keywords: &[SQL_WORDS],
                types: &[SQL_TYPES, SQL_NAMES],
                lines: &["--", "#"],
                blocks: &[("/*", "*/")],
                any_case: true,
                ..NONE
            },
            Self::Yaml => Syntax {
                keywords: &["false null true yes no on off"],
                lines: &["#"],
                properties: true,
                any_case: true,
                ..NONE
            },
            Self::Dockerfile => Syntax {
                keywords: &[DOCKERFILE_WORDS],
                lines: &["#"],
                any_case: true,
                ..NONE
            },
            Self::Lua => Syntax {
                keywords: &[LUA_WORDS],
                types: &[LUA_NAMES],
                lines: &["--"],
                blocks: &[("--[[", "]]"), ("--[=[", "]=]")],
                ..NONE
            },
            Self::Plain | Self::Html | Self::Css | Self::Markdown => return None,
        })
    }
}

/// The coloured parts of `source`, in order. What is between them has the
/// colour of the text around.
pub(crate) fn tokens(source: &str, language: Language) -> Vec<(Kind, Range<usize>)> {
    let syntax = language.syntax();
    let syntax = syntax.as_ref().map(|syntax| (syntax, Words::new(syntax)));
    let mut scan = Scan {
        text: source,
        dead: vec![],
        run: (0, 0),
    };
    let mut out: Vec<(Kind, Range<usize>)> = vec![];
    let mut at = 0;
    while at < source.len() {
        let (kind, end) = match (&syntax, language) {
            (Some((syntax, words)), _) => scan.generic(at, syntax, words),
            (None, Language::Html) => scan.markup(at),
            (None, Language::Css) => scan.css(at),
            _ => break,
        };
        if let Some(kind) = kind {
            match out.last_mut() {
                Some((last, range)) if *last == kind && range.end == at => range.end = end,
                _ => out.push((kind, at..end)),
            }
        }
        at = end;
    }
    out
}

/// What stands at a place, if it has a colour, and where the search goes on.
type Step = (Option<Kind>, usize);

struct Scan<'a> {
    text: &'a str,
    /// For what opens a string or a comment, a place before which another
    /// one like it never closes: the search for its end is not made again.
    dead: Vec<(&'static str, usize)>,
    /// Where the last run of a name's letters ends, and the blanks after it.
    /// A name cut short at its start ends in the same place.
    run: (usize, usize),
}
impl<'a> Scan<'a> {
    fn rest(&self, at: usize) -> &'a str {
        &self.text[at..]
    }
    fn is(&self, at: usize, what: &str) -> bool {
        self.rest(at).starts_with(what)
    }
    /// Where the run of characters like `of` from `at` ends.
    fn past(&self, at: usize, of: impl Fn(char) -> bool) -> usize {
        self.text.len() - self.rest(at).trim_start_matches(of).len()
    }
    /// `\b`.
    fn edge(&self, at: usize) -> bool {
        self.text[..at].ends_with(letter) != self.rest(at).starts_with(letter)
    }
    /// `find` from `at` for what `open` starts, or None at once where it is
    /// known to fail. It gives the end, or where any other one fails too.
    fn closed(
        &mut self,
        open: &'static str,
        at: usize,
        find: impl Fn(&str) -> Result<usize, usize>,
    ) -> Option<usize> {
        if !self.is(at, open) {
            return None;
        }
        let i = match self.dead.iter().position(|(o, _)| *o == open) {
            Some(i) => i,
            None => {
                self.dead.push((open, 0));
                self.dead.len() - 1
            }
        };
        if at < self.dead[i].1 {
            return None;
        }
        let from = at + open.len();
        match find(self.rest(from)) {
            Ok(end) => Some(from + end),
            Err(end) => {
                self.dead[i].1 = from + end;
                None
            }
        }
    }
    /// A block up to the first `close`.
    fn block(&mut self, open: &'static str, at: usize, close: &str) -> Option<usize> {
        self.closed(open, at, |rest| {
            rest.find(close).map(|i| i + close.len()).ok_or(rest.len())
        })
    }
    /// A string in `quote`. A backslash takes the character after it, a line
    /// break only where `over` says so for it and for one on its own.
    fn quoted(&mut self, quote: &'static str, at: usize, over: (bool, bool)) -> Option<usize> {
        let breaks = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
        self.closed(quote, at, |rest| {
            let mut chars = rest.char_indices();
            while let Some((i, c)) = chars.next() {
                match c {
                    '\\' => match chars.next() {
                        Some((_, next)) if over.0 || !breaks(next) => {}
                        _ => return Err(i),
                    },
                    '\n' if !over.1 => return Err(i),
                    _ if rest[i..].starts_with(quote) => return Ok(i + quote.len()),
                    _ => {}
                }
            }
            Err(rest.len())
        })
    }
    /// One character on, without a colour.
    fn next(&self, at: usize) -> Step {
        let c = self.rest(at).chars().next();
        (None, at + c.map_or(1, char::len_utf8))
    }
    /// The run of `of` around `at`: where it ends and where the blanks after
    /// it do.
    fn name(&mut self, at: usize, of: impl Fn(char) -> bool) -> (usize, usize) {
        if self.run.0 <= at {
            let end = self.past(at, of);
            self.run = (end, self.past(end, space));
        }
        self.run
    }
    /// `\d+` with a fraction, an exponent where `powers` allows one, and a
    /// word's edge after them; without the last of them where that has none.
    fn number(&self, at: usize, powers: Option<bool>) -> Option<usize> {
        let digits = |at| self.past(at, |c| c.is_ascii_digit());
        let whole = digits(at);
        if whole == at {
            return None;
        }
        let part = Some(whole + 1).filter(|&from| self.is(whole, ".") && digits(from) > from);
        let part = part.map(digits);
        let power = |from: usize| {
            let any_case = powers?;
            let rest = self.rest(from);
            if !(rest.starts_with('e') || any_case && rest.starts_with('E')) {
                return None;
            }
            let sign = usize::from(rest[1..].starts_with(['+', '-']));
            let from = from + 1 + sign;
            Some(digits(from)).filter(|&end| end > from)
        };
        let ends = [part.and_then(power), part, power(whole), Some(whole)];
        ends.into_iter().flatten().find(|&end| self.edge(end))
    }

    fn generic(&mut self, at: usize, syntax: &Syntax, words: &Words) -> Step {
        let dull = words.dull(self.rest(at));
        if dull > 0 {
            return (None, at + dull);
        }
        for &(open, close) in syntax.blocks {
            if let Some(end) = self.block(open, at, close) {
                return (Some(Kind::Comment), end);
            }
        }
        if syntax.lines.iter().any(|open| self.is(at, open)) {
            return (Some(Kind::Comment), self.past(at, |c| c != '\n'));
        }
        for quote in ["\"\"\"", "'''"] {
            if syntax.triple
                && let Some(end) = self.block(quote, at, quote)
            {
                return (Some(Kind::Text), end);
            }
        }
        if syntax.backticks
            && let Some(end) = self.quoted("`", at, (true, true))
        {
            return (Some(Kind::Text), end);
        }
        for quote in ["\"", "'"] {
            if let Some(end) = self.quoted(quote, at, (false, false)) {
                return (Some(Kind::Text), end);
            }
        }
        let rest = self.rest(at);
        let from = at + usize::from(rest.starts_with('-'));
        if self.rest(from).starts_with(|c: char| c.is_ascii_digit()) && self.edge(from) {
            let any = syntax.any_case;
            let based = |mark: char, digit: fn(char, bool) -> bool| {
                let rest = self.rest(from).strip_prefix('0')?;
                let marked =
                    rest.starts_with(mark) || any && rest.starts_with(mark.to_ascii_uppercase());
                let end = marked.then(|| self.past(from + 2, |c| digit(c, any)))?;
                (end > from + 2 && self.edge(end)).then_some(end)
            };
            let hex = |c: char, any| c.is_ascii_hexdigit() && (any || !c.is_ascii_uppercase());
            let end = based('x', hex)
                .or_else(|| based('b', |c, _| matches!(c, '0' | '1')))
                .or_else(|| self.number(from, Some(any)));
            if let Some(end) = end {
                return (Some(Kind::Number), end);
            }
        }
        let first = |c: char| c.is_ascii_alphabetic() || c == '_';
        if syntax.properties && rest.starts_with(first) {
            let (end, next) = self.name(at, |c| letter(c) || matches!(c, '.' | '-'));
            if self.is(next, ":") {
                return (Some(Kind::Type), end);
            }
        }
        if !rest.starts_with(|c: char| first(c) || c == '$') {
            return self.next(at);
        }
        let end = self.past(at, |c| letter(c) || matches!(c, '$' | '-'));
        let kind = words.kind(&self.text[at..end]).or_else(|| {
            let next = self.past(end, space);
            self.is(next, "(").then_some(Kind::Function)
        });
        (kind, end)
    }

    fn markup(&mut self, at: usize) -> Step {
        // A comment ends where a browser ends it: at once in the empty
        // `<!-->` and `<!--->`, and also at `--!>`.
        let comment = self.closed("<!--", at, |rest| {
            let empty = [">", "->"].iter().find(|end| rest.starts_with(**end));
            let mut ends = rest.match_indices('>').filter(|&(i, _)| {
                let text = &rest[..i];
                text.ends_with("--") || text.ends_with("--!")
            });
            empty
                .map(|end| end.len())
                .or_else(|| ends.next().map(|(i, _)| i + 1))
                .ok_or(rest.len())
        });
        if let Some(end) = comment {
            return (Some(Kind::Comment), end);
        }
        for quote in ["\"", "'"] {
            if let Some(end) = self.quoted(quote, at, (false, true)) {
                return (Some(Kind::Text), end);
            }
        }
        let rest = self.rest(at);
        let name = |c: char| letter(c) || matches!(c, ':' | '.' | '-');
        if let Some(tag) = rest.strip_prefix('<') {
            let from = at + 1 + usize::from(tag.starts_with('/'));
            if self
                .rest(from)
                .starts_with(|c: char| c.is_ascii_alphabetic())
            {
                return (Some(Kind::Keyword), self.past(from, name));
            }
        }
        for close in ["/>", ">"] {
            if rest.starts_with(close) {
                return (Some(Kind::Keyword), at + close.len());
            }
        }
        if rest.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | ':')) {
            let (end, next) = self.name(at, name);
            if self.is(next, "=") {
                return (Some(Kind::Type), end);
            }
        }
        if let Some(entity) = rest.strip_prefix('&') {
            let code = |from: usize, of: fn(char) -> bool| {
                let end = self.past(from, of);
                (end > from && self.is(end, ";")).then_some(end + 1)
            };
            let end = match entity.strip_prefix('#') {
                Some(number) if number.starts_with(['x', 'X']) => {
                    code(at + 3, |c| c.is_ascii_hexdigit())
                }
                Some(_) => code(at + 2, |c| c.is_ascii_digit()),
                None => code(at + 1, letter),
            };
            if let Some(end) = end {
                return (Some(Kind::Text), end);
            }
        }
        let from = at + usize::from(rest.starts_with('-'));
        if self.rest(from).starts_with(|c: char| c.is_ascii_digit())
            && self.edge(from)
            && let Some(end) = self.number(from, None)
        {
            return (Some(Kind::Number), end);
        }
        self.next(at)
    }

    fn css(&mut self, at: usize) -> Step {
        if let Some(end) = self.block("/*", at, "*/") {
            return (Some(Kind::Comment), end);
        }
        for quote in ["\"", "'"] {
            if let Some(end) = self.quoted(quote, at, (false, true)) {
                return (Some(Kind::Text), end);
            }
        }
        let rest = self.rest(at);
        let name = |c: char| letter(c) || c == '-';
        let first = |c: char| c.is_ascii_alphabetic() || c == '_';
        if let Some(hex) = rest.strip_prefix('#') {
            let word = &hex[..hex.len() - hex.trim_start_matches(letter).len()];
            if (3..=8).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_hexdigit()) {
                return (Some(Kind::Text), at + 1 + word.len());
            }
        }
        if rest.starts_with('@') {
            let end = self.past(at + 1, name);
            if end > at + 1 {
                return (Some(Kind::Keyword), end);
            }
        }
        let dashes = [2, 1]
            .into_iter()
            .find(|&n| rest.starts_with(&"--"[..n]) && rest[n..].starts_with(first));
        if let Some(n) = dashes {
            return (Some(Kind::Type), self.past(at + n, name));
        }
        if rest.starts_with(first) {
            let (end, next) = self.name(at, name);
            if self.is(next, ":") {
                return (Some(Kind::Type), end);
            }
        }
        if let Some(end) = self.measure(at + usize::from(rest.starts_with('-'))) {
            return (Some(Kind::Number), end);
        }
        if rest.starts_with(|c: char| first(c) || c == '-') {
            let (end, _) = self.name(at, name);
            if self.is(end, "(") {
                return (Some(Kind::Function), end);
            }
        }
        self.next(at)
    }
    /// A number of CSS with its unit: `.5em`, `10%`, `12`.
    fn measure(&self, at: usize) -> Option<usize> {
        let digits = |at| self.past(at, |c| c.is_ascii_digit());
        let whole = digits(at);
        let part = Some(whole + 1).filter(|&from| self.is(whole, ".") && digits(from) > from);
        [part.map(digits), Some(whole).filter(|&end| end > at)]
            .into_iter()
            .flatten()
            .find_map(|end| {
                let unit = if self.is(end, "%") {
                    end + 1
                } else {
                    self.past(end, |c| c.is_ascii_alphabetic())
                };
                [unit, end].into_iter().find(|&end| self.edge(end))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the web's `tokenizeCode` answers for the same code.
    #[test]
    fn code_is_coloured_as_on_the_web() {
        let cases: &[(Language, &str, &[&str])] = &[
            (
                Language::TypeScript,
                "const x: Map<string> = f (1.5e3, -0x1F, 0b12, 2px); // f(",
                &["k:const", "t:Map", "k:string", "f:f", "n:1.5e3", "c:// f("],
            ),
            (
                Language::TypeScript,
                "a-b(1) $x() \"a\\\"b\" 'z\nq' `l1\n\\`l2` /* a */ b /* c",
                &[
                    "f:a-b",
                    "n:1",
                    "f:$x",
                    "s:\"a\\\"b\"",
                    "s:`l1\n\\`l2`",
                    "c:/* a */",
                ],
            ),
            (
                Language::Json,
                "{\"a\": 1, b.c-d : true, e:null}",
                &["s:\"a\"", "n:1", "t:b.c-d", "k:true", "t:e", "k:null"],
            ),
            (
                Language::Bash,
                "echo \"$HOME\" # \"x\nif foo; then `a` fi",
                &[
                    "t:echo",
                    "s:\"$HOME\"",
                    "c:# \"x",
                    "k:if",
                    "k:then",
                    "s:`a`",
                    "k:fi",
                ],
            ),
            (
                Language::PowerShell,
                "<# a\n#> GET-CONTENT If 0XFF 1E5",
                &["c:<# a\n#>", "t:GET-CONTENT", "k:If", "n:0XFF", "n:1E5"],
            ),
            (
                Language::Python,
                "def f(a): \"\"\"x\n\"y\"\"\" '''q return 'a",
                &["k:def", "f:f", "s:\"\"\"x\n\"y\"\"\"", "s:'''q return '"],
            ),
            (
                Language::Html,
                "<!--> <a-b c:d = \"x\ny\" e>1</a-b><br/> &amp; &#38; &#X26; &no <!-- z --- > ---> 12.5 <!-- a --!> b=1 <!-- q",
                &[
                    "c:<!-->",
                    "k:<a-b",
                    "t:c:d",
                    "s:\"x\ny\"",
                    "k:>",
                    "n:1",
                    "k:</a-b><br/>",
                    "s:&amp;",
                    "s:&#38;",
                    "s:&#X26;",
                    "c:<!-- z --- > --->",
                    "n:12.5",
                    "c:<!-- a --!>",
                    "t:b",
                    "n:1",
                ],
            ),
            (
                Language::Html,
                "a1.2 - 3 'it\\\n x' &#x; é=1",
                &["n:2", "n:3", "n:1"],
            ),
            (
                Language::Css,
                "@media (min-width:10.5em){.a1 #fff #abcdefabc{--x-y:-1.5px;color:rgb(1,2,3%)}} /* k",
                &[
                    "k:@media",
                    "t:min-width",
                    "n:10.5em",
                    "n:1",
                    "s:#fff",
                    "t:--x-y",
                    "n:-1.5px",
                    "t:color",
                    "f:rgb",
                    "n:1",
                    "n:2",
                    "n:3",
                ],
            ),
            (
                Language::Css,
                "-webkit-box: 5% 5%a 12. .5 url( translate() a  :b 1.5x2 \"q",
                &[
                    "t:-webkit-box",
                    "n:5",
                    "n:5%",
                    "n:12",
                    "n:.5",
                    "f:url",
                    "f:translate",
                    "t:a",
                    "n:1",
                    "n:2",
                ],
            ),
            (
                Language::Scss,
                "$a: 1; @include b(2); // z\n a:b",
                &["n:1", "k:include", "f:b", "n:2", "c:// z", "t:a"],
            ),
            (
                Language::Sql,
                "SELECT Count(*) FROM t -- x\n/* y */ # z\nwhere a='b'",
                &[
                    "k:SELECT",
                    "t:Count",
                    "k:FROM",
                    "c:-- x",
                    "c:/* y */",
                    "c:# z",
                    "k:where",
                    "s:'b'",
                ],
            ),
            (
                Language::Ruby,
                "=begin\nx\n=end def a # b",
                &["c:=begin\nx\n=end", "k:def", "c:# b"],
            ),
            (
                Language::Yaml,
                "a.b-c: YES # d\n- e: 12",
                &["t:a.b-c", "k:YES", "c:# d", "t:e", "n:12"],
            ),
            (
                Language::Lua,
                "--[[ a ]] local --[=[ b ]=] x -- [[ c\nprint \"a\" --[[ z",
                &[
                    "c:--[[ a ]]",
                    "k:local",
                    "c:--[=[ b ]=]",
                    "c:-- [[ c",
                    "t:print",
                    "s:\"a\"",
                    "c:--[[ z",
                ],
            ),
            (
                Language::Php,
                "$this->a(b) // c\n# d\n/* e */ echo",
                &["f:a", "c:// c", "c:# d", "c:/* e */", "k:echo"],
            ),
            (
                Language::Kotlin,
                "val s = \"\"\"a\"b\"\"\" 1.toString()",
                &["k:val", "s:\"\"\"a\"b\"\"\"", "n:1", "f:toString"],
            ),
            (Language::Markdown, "# const x = 1", &[]),
        ];
        for &(language, source, want) in cases {
            let got = tokens(source, language).into_iter().map(|(kind, range)| {
                let kind = match kind {
                    Kind::Keyword => 'k',
                    Kind::Text => 's',
                    Kind::Comment => 'c',
                    Kind::Number => 'n',
                    Kind::Type => 't',
                    Kind::Function => 'f',
                };
                format!("{kind}:{}", &source[range])
            });
            assert_eq!(got.collect::<Vec<_>>(), want, "{source}");
        }
    }
    #[test]
    fn a_long_paste_is_read_once() {
        for (language, piece) in [
            (Language::Html, "<!--"),
            (Language::Html, "a"),
            (Language::Css, "a-"),
            (Language::Css, "\"\\\""),
            (Language::Scss, "a-"),
            (Language::Kotlin, "\"\"\" "),
            (Language::JavaScript, "`\\"),
            (Language::JavaScript, "/*"),
            (Language::Lua, "--[["),
        ] {
            let begun = std::time::Instant::now();
            tokens(&piece.repeat(300_000 / piece.len()), language);
            assert!(begun.elapsed().as_secs() < 5, "{language:?} {piece:?}");
        }
    }
}
