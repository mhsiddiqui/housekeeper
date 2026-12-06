//! Reading POSIX shell and fish startup files without running them (D62): each line that sets a variable, changes
//! `PATH`, defines an alias or loads another file, and whether it runs only under a condition.
//!
//! A small lexer splits the text into words and operators as the shell would (quotes, `$NAME`, `${NAME:-word}`,
//! `$(…)`, backslashes, comments, here-documents); a parser follows the blocks (`if`, `case`, loops, functions) and
//! keeps the commands that set something. Nothing is evaluated: values stay pieces that the walker resolves with the
//! variables earlier files set.

use std::collections::HashSet;

use super::is_secret;

/// Which shell language a file is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dialect {
    /// POSIX shell, which bash and zsh share for the lines that set things.
    Sh,
    Fish,
}

/// Part of a word, as the shell puts it together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Piece {
    /// Text outside quotes.
    Text(String),
    /// Text inside quotes.
    Quoted(String),
    /// The home folder: `~` at the start of a word or after `:` or `=`.
    Home,
    /// `$NAME` or `${NAME}`.
    Var(String),
    /// `${NAME:-word}` (`alt` false: the variable, or else the word) or `${NAME:+word}` (`alt`: the word when the
    /// variable is set).
    Default { name: String, word: Word, alt: bool },
    /// What only running something tells (`$(…)`, backquotes, `$1`, `${#NAME}`), as written.
    Computed(String),
}

pub(super) type Word = Vec<Piece>;

/// A shell a condition tests for: `[ -n "$BASH_VERSION" ]` holds in bash alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Guard {
    pub shell: &'static str,
    pub holds: bool,
}

/// A command that sets something, at its line (1-based).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Statement {
    pub line: usize,
    /// Inside `if`, `case`, a loop, a function or a subshell, after `&&` or `||`, or in a pipeline.
    pub conditional: bool,
    /// Inside a function's body: it runs only when the function is called, so it changes nothing the lines after it
    /// see.
    pub in_function: bool,
    pub guards: Vec<Guard>,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Action {
    /// `NAME=value`, `export NAME=value`, `set -gx NAME value…`: the words of the value (a fish list has several).
    Set {
        name: String,
        value: Vec<Word>,
        export: bool,
    },
    /// `export NAME`: the variable, set before or after, is part of the environment.
    Export(String),
    /// Folders put before (`append` false) or after what `PATH` holds: `fish_add_path`, zsh's `path+=(…)`.
    AddPath {
        folders: Vec<Word>,
        append: bool,
    },
    Alias {
        name: String,
        value: String,
    },
    /// `. file`, `source file`.
    Source(Word),
    /// `set -a` (true) and `set +a` (false): every variable set in between is exported.
    AllExport(bool),
    /// `eval …`, or `export` of a name only running it tells: may set anything.
    Unknown,
}

/// What a startup file sets.
#[derive(Debug, Default)]
pub(super) struct Parsed {
    pub statements: Vec<Statement>,
    /// Names exported anywhere in the file (`export NAME`, a flag), so an assignment before the export counts.
    pub exported: HashSet<String>,
    /// Lines that set a variable whose value is a secret (D65); no entry shows them.
    pub secret_lines: HashSet<usize>,
    /// Lines that start or end inside a block (`if`, `case`, a loop, a function, `{ … }`), or that are part of a
    /// command, a word or a here-document going on over several lines: taking one out alone could break the file.
    pub tied: HashSet<usize>,
}

impl Parsed {
    pub(super) fn push(&mut self, statement: Statement) {
        match &statement.action {
            Action::Set { name, export, .. } => {
                if *export {
                    self.exported.insert(name.clone());
                }
                if is_secret(name) {
                    self.secret_lines.insert(statement.line);
                }
            }
            Action::Export(name) => {
                self.exported.insert(name.clone());
            }
            _ => {}
        }
        self.statements.push(statement);
    }
}

/// Reads `text` as `dialect`.
pub(super) fn parse(text: &str, dialect: Dialect) -> Parsed {
    let (tokens, joined) = Lexer::new(text, dialect).run();
    let mut parser = Parser {
        dialect,
        stack: Vec::new(),
        parsed: Parsed::default(),
    };
    let mut chain = Chain::default();
    let mut command: Vec<(Token, usize)> = Vec::new();
    // Each line with a token, and how many blocks are open when it starts.
    let mut starts: Vec<(usize, usize)> = Vec::new();
    for (token, line) in tokens {
        if starts.last().is_none_or(|(last, _)| *last != line) {
            starts.push((line, parser.stack.len()));
        }
        let separator = match token {
            Token::Newline => None,
            Token::Op(op) if op != Op::Open && op != Op::Close => Some(op),
            other => {
                command.push((other, line));
                continue;
            }
        };
        if command.is_empty() {
            // A line break after `&&` continues the list; anything else ends it.
            if separator.is_some() {
                chain = Chain::default();
            }
            continue;
        }
        let in_pipe = separator == Some(Op::Pipe);
        let this = Chain {
            conditional: chain.conditional || in_pipe,
            guards: chain.guards.clone(),
            tested: chain.tested.clone().filter(|_| !in_pipe),
        };
        parser.command(&command, &this);
        chain = match separator {
            Some(op @ (Op::And | Op::Or)) => {
                let mut guards = chain.guards;
                if let Some(guard) = guard_of(dialect, &command) {
                    guards.push(Guard {
                        holds: guard.holds == (op == Op::And),
                        ..guard
                    });
                }
                Chain {
                    conditional: true,
                    guards,
                    tested: (op == Op::And && !chain.conditional && dialect == Dialect::Sh)
                        .then(|| file_test(&command))
                        .flatten(),
                }
            }
            Some(Op::Pipe) => Chain {
                conditional: true,
                guards: chain.guards,
                tested: None,
            },
            _ => Chain::default(),
        };
        command.clear();
    }
    if !command.is_empty() {
        parser.command(&command, &chain);
    }
    let open_at_end = parser.stack.len();
    let mut tied = joined;
    for (at, (line, open)) in starts.iter().enumerate() {
        let open_after = starts.get(at + 1).map_or(open_at_end, |(_, open)| *open);
        if *open > 0 || open_after > 0 {
            tied.insert(*line);
        }
    }
    parser.parsed.tied = tied;
    parser.parsed
}

/// Reads `text` as one word, with `$NAME` and `${NAME:-word}` and quotes (the value in a `NAME=value` line).
pub(super) fn word(text: &str) -> Word {
    let mut lexer = Lexer::new(text, Dialect::Sh);
    lexer.read_word(true).map(|(pieces, _, _)| pieces).unwrap_or_default()
}

/// The word as written, without its quotes: `ls -alF` for `'ls -alF'`, `$HOME/bin` for `"$HOME/bin"`.
pub(super) fn render(word: &Word) -> String {
    let mut out = String::new();
    for piece in word {
        match piece {
            Piece::Text(text) | Piece::Quoted(text) | Piece::Computed(text) => out.push_str(text),
            Piece::Home => out.push('~'),
            Piece::Var(name) => {
                out.push('$');
                out.push_str(name);
            }
            Piece::Default { name, word, alt } => {
                out.push_str(&format!("${{{name}:{}{}}}", if *alt { '+' } else { '-' }, render(word)));
            }
        }
    }
    out
}

/// The text of a word that holds no expansion.
fn literal(word: &Word) -> Option<String> {
    let mut out = String::new();
    for piece in word {
        match piece {
            Piece::Text(text) | Piece::Quoted(text) => out.push_str(text),
            _ => return None,
        }
    }
    Some(out)
}

/// A variable name: a letter or `_`, then letters, digits and `_`.
pub(super) fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word { pieces: Word, raw: String, quoted: bool },
    Op(Op),
    Newline,
}

impl Token {
    /// A reserved word or command name written without quotes.
    fn keyword(&self) -> Option<&str> {
        match self {
            Token::Word {
                pieces, quoted: false, ..
            } => match pieces.as_slice() {
                [Piece::Text(text)] => Some(text.as_str()),
                _ => None,
            },
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    /// `;`
    Semi,
    /// `;;`, which ends a `case` item.
    CaseEnd,
    And,
    Or,
    Pipe,
    Background,
    Open,
    Close,
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    dialect: Dialect,
    /// Here-documents whose text starts on the next line: the word that ends each, and whether tabs before it are
    /// allowed (`<<-`).
    heredocs: Vec<(String, bool)>,
    tokens: Vec<(Token, usize)>,
    /// Lines a command, a word or a here-document goes on over, which cannot be taken out alone.
    joined: HashSet<usize>,
}

impl Lexer {
    fn new(text: &str, dialect: Dialect) -> Self {
        Self {
            chars: text.chars().collect(),
            pos: 0,
            line: 1,
            dialect,
            heredocs: Vec::new(),
            tokens: Vec::new(),
            joined: HashSet::new(),
        }
    }

    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.pos + ahead).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    fn op(&mut self, op: Op, len: usize) {
        self.tokens.push((Token::Op(op), self.line));
        for _ in 0..len {
            self.bump();
        }
    }

    fn run(mut self) -> (Vec<(Token, usize)>, HashSet<usize>) {
        let sh = self.dialect == Dialect::Sh;
        while let Some(c) = self.peek(0) {
            let line = self.line;
            match c {
                ' ' | '\t' | '\r' => {
                    self.bump();
                }
                '\\' if self.peek(1) == Some('\n') => {
                    self.bump();
                    self.bump();
                }
                '\n' => {
                    // A line ending in `&&`, `||` or `|` goes on in the next.
                    if matches!(self.tokens.last(), Some((Token::Op(Op::And | Op::Or | Op::Pipe), _))) {
                        self.joined.extend([line, line + 1]);
                    }
                    self.tokens.push((Token::Newline, line));
                    self.bump();
                    if !self.heredocs.is_empty() {
                        self.skip_heredocs();
                        self.joined.extend(line..self.line);
                    }
                    continue;
                }
                '#' => {
                    while self.peek(0).is_some_and(|c| c != '\n') {
                        self.bump();
                    }
                }
                ';' if sh && matches!(self.peek(1), Some(';' | '&')) => {
                    let len = if self.peek(2) == Some('&') { 3 } else { 2 };
                    self.op(Op::CaseEnd, len);
                }
                ';' => self.op(Op::Semi, 1),
                '&' if self.peek(1) == Some('&') => self.op(Op::And, 2),
                '&' if self.peek(1) == Some('>') => {
                    self.bump();
                    self.redirect();
                }
                '&' => self.op(Op::Background, 1),
                '|' if self.peek(1) == Some('|') => self.op(Op::Or, 2),
                '|' if self.peek(1) == Some('&') => self.op(Op::Pipe, 2),
                '|' => self.op(Op::Pipe, 1),
                '(' if sh => self.op(Op::Open, 1),
                ')' if sh => self.op(Op::Close, 1),
                '<' | '>' => self.redirect(),
                _ => {
                    // `None` is a descriptor number before a redirection (`2>/dev/null`); the redirection comes next.
                    if let Some((pieces, raw, quoted)) = self.read_word(false) {
                        self.tokens.push((Token::Word { pieces, raw, quoted }, line));
                    }
                }
            }
            if self.line > line {
                self.joined.extend(line..=self.line);
            }
        }
        (self.tokens, self.joined)
    }

    /// A redirection and its target, which is dropped; a here-document's end word is remembered.
    fn redirect(&mut self) {
        let mut op = String::new();
        while let Some(c) = self.peek(0) {
            if matches!(c, '<' | '>' | '&' | '|' | '?') || (c == '-' && op == "<<") {
                op.push(c);
                self.bump();
            } else {
                break;
            }
        }
        while matches!(self.peek(0), Some(' ' | '\t')) {
            self.bump();
        }
        if op.ends_with('&') {
            while self.peek(0).is_some_and(|c| c.is_ascii_digit() || c == '-') {
                self.bump();
            }
            return;
        }
        // Process substitution, `<(kubectl completion bash)`: what it reads is only known by running it.
        if self.peek(0) == Some('(') && (op == "<" || op == ">") {
            self.balanced('(', ')');
            return;
        }
        let target = self.read_word(false);
        if op == "<<" || op == "<<-" {
            if let Some((pieces, raw, _)) = target {
                let end = literal(&pieces).unwrap_or(raw);
                self.heredocs.push((end, op == "<<-"));
            }
        }
    }

    fn skip_heredocs(&mut self) {
        for (end, tabs) in std::mem::take(&mut self.heredocs) {
            loop {
                let mut line = String::new();
                while let Some(c) = self.bump() {
                    if c == '\n' {
                        break;
                    }
                    line.push(c);
                }
                let line = if tabs { line.trim_start_matches('\t') } else { &line };
                if line == end || self.peek(0).is_none() {
                    break;
                }
            }
        }
    }

    fn ends_word(&self, c: char) -> bool {
        match c {
            ' ' | '\t' | '\r' | '\n' | ';' | '&' | '|' | '<' | '>' => true,
            '(' | ')' => self.dialect == Dialect::Sh,
            _ => false,
        }
    }

    /// The word starting here: its pieces, its text as written, and whether any of it was quoted. `whole` reads to
    /// the end of the text, spaces included. `None` for a descriptor number before a redirection.
    fn read_word(&mut self, whole: bool) -> Option<(Word, String, bool)> {
        let start = self.pos;
        let mut pieces: Word = Vec::new();
        let mut text = String::new();
        let mut quoted = false;
        while let Some(c) = self.peek(0) {
            if !whole && self.ends_word(c) {
                if matches!(c, '<' | '>')
                    && pieces.is_empty()
                    && !text.is_empty()
                    && text.chars().all(|c| c.is_ascii_digit())
                {
                    return None;
                }
                break;
            }
            match c {
                '\\' => {
                    self.bump();
                    match self.bump() {
                        Some('\n') | None => {}
                        Some(next) => text.push(next),
                    }
                }
                '\'' => {
                    flush(&mut text, &mut pieces);
                    quoted = true;
                    self.bump();
                    let inside = self.single_quoted();
                    pieces.push(Piece::Quoted(inside));
                }
                '"' => {
                    flush(&mut text, &mut pieces);
                    quoted = true;
                    self.bump();
                    self.double_quoted(&mut pieces);
                }
                '$' => {
                    flush(&mut text, &mut pieces);
                    self.bump();
                    if self.dialect == Dialect::Sh && self.peek(0) == Some('\'') {
                        quoted = true;
                    }
                    self.dollar(&mut pieces);
                }
                '`' if self.dialect == Dialect::Sh => {
                    flush(&mut text, &mut pieces);
                    let raw = self.backquoted();
                    pieces.push(Piece::Computed(raw));
                }
                '(' if self.dialect == Dialect::Fish => {
                    flush(&mut text, &mut pieces);
                    let raw = self.balanced('(', ')');
                    pieces.push(Piece::Computed(raw));
                }
                '~' if ((pieces.is_empty() && text.is_empty()) || text.ends_with([':', '=']))
                    && self
                        .peek(1)
                        .is_none_or(|next| next == '/' || next == ':' || self.ends_word(next)) =>
                {
                    flush(&mut text, &mut pieces);
                    self.bump();
                    pieces.push(Piece::Home);
                }
                _ => {
                    text.push(c);
                    self.bump();
                }
            }
        }
        flush(&mut text, &mut pieces);
        let raw = self.chars[start..self.pos].iter().collect();
        Some((pieces, raw, quoted))
    }

    /// After the opening quote: the text up to the closing one.
    fn single_quoted(&mut self) -> String {
        let mut text = String::new();
        while let Some(c) = self.bump() {
            match c {
                '\'' => break,
                '\\' if self.dialect == Dialect::Fish && matches!(self.peek(0), Some('\'' | '\\')) => {
                    text.extend(self.bump());
                }
                _ => text.push(c),
            }
        }
        text
    }

    /// After the opening quote: text and expansions up to the closing one.
    fn double_quoted(&mut self, pieces: &mut Word) {
        let before = pieces.len();
        let mut text = String::new();
        let flush = |text: &mut String, pieces: &mut Word| {
            if !text.is_empty() {
                pieces.push(Piece::Quoted(std::mem::take(text)));
            }
        };
        while let Some(c) = self.peek(0) {
            match c {
                '"' => {
                    self.bump();
                    break;
                }
                '\\' => {
                    self.bump();
                    match self.peek(0) {
                        Some('\n') => {
                            self.bump();
                        }
                        Some(next @ ('$' | '"' | '\\')) => {
                            text.push(next);
                            self.bump();
                        }
                        Some('`') if self.dialect == Dialect::Sh => {
                            text.push('`');
                            self.bump();
                        }
                        _ => text.push('\\'),
                    }
                }
                '$' => {
                    flush(&mut text, pieces);
                    self.bump();
                    self.dollar(pieces);
                }
                '`' if self.dialect == Dialect::Sh => {
                    flush(&mut text, pieces);
                    let raw = self.backquoted();
                    pieces.push(Piece::Computed(raw));
                }
                _ => {
                    text.push(c);
                    self.bump();
                }
            }
        }
        flush(&mut text, pieces);
        if pieces.len() == before {
            pieces.push(Piece::Quoted(String::new()));
        }
    }

    /// After a `$`.
    fn dollar(&mut self, pieces: &mut Word) {
        let mut end = self.pos;
        while let Some(c) = self.chars.get(end).copied() {
            let fits = c.is_ascii_alphanumeric() || c == '_';
            if !fits || (end == self.pos && c.is_ascii_digit()) {
                break;
            }
            end += 1;
        }
        if end > self.pos {
            let name: String = self.chars[self.pos..end].iter().collect();
            self.pos = end;
            if self.dialect == Dialect::Fish && self.peek(0) == Some('[') {
                let index = self.balanced('[', ']');
                pieces.push(Piece::Computed(format!("${name}{index}")));
            } else {
                pieces.push(Piece::Var(name));
            }
            return;
        }
        match (self.dialect, self.peek(0)) {
            (_, Some('(')) => {
                let raw = self.balanced('(', ')');
                pieces.push(Piece::Computed(format!("${raw}")));
            }
            (Dialect::Sh, Some('{')) => {
                let raw = self.balanced('{', '}');
                let inside = raw.strip_prefix('{').unwrap_or(&raw);
                pieces.push(braced(inside.strip_suffix('}').unwrap_or(inside)));
            }
            (Dialect::Sh, Some(c)) if c.is_ascii_digit() || "@*#?$!-".contains(c) => {
                self.bump();
                pieces.push(Piece::Computed(format!("${c}")));
            }
            (Dialect::Sh, Some('\'')) => {
                self.bump();
                let mut text = String::new();
                while let Some(c) = self.bump() {
                    match c {
                        '\'' => break,
                        '\\' => {
                            text.push('\\');
                            text.extend(self.bump());
                        }
                        _ => text.push(c),
                    }
                }
                pieces.push(Piece::Quoted(text));
            }
            (Dialect::Sh, Some('"')) => {
                self.bump();
                self.double_quoted(pieces);
            }
            (Dialect::Fish, Some('$')) => {
                let mut raw = String::from("$");
                while let Some(c) = self
                    .peek(0)
                    .filter(|c| *c == '$' || c.is_ascii_alphanumeric() || *c == '_')
                {
                    raw.push(c);
                    self.bump();
                }
                pieces.push(Piece::Computed(raw));
            }
            _ => pieces.push(Piece::Text("$".into())),
        }
    }

    /// From an opening `open` to its matching `close`, quotes and escapes skipped over; the text as written.
    fn balanced(&mut self, open: char, close: char) -> String {
        let mut raw = String::new();
        let mut depth = 0usize;
        while let Some(c) = self.bump() {
            raw.push(c);
            match c {
                '\\' => raw.extend(self.bump()),
                '\'' | '"' => {
                    while let Some(inner) = self.bump() {
                        raw.push(inner);
                        if inner == '\\' && c == '"' {
                            raw.extend(self.bump());
                        } else if inner == c {
                            break;
                        }
                    }
                }
                _ if c == open => depth += 1,
                _ if c == close => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
        raw
    }

    /// From an opening backquote to the closing one; the text as written.
    fn backquoted(&mut self) -> String {
        let mut raw = String::new();
        raw.extend(self.bump());
        while let Some(c) = self.bump() {
            raw.push(c);
            match c {
                '\\' => raw.extend(self.bump()),
                '`' => break,
                _ => {}
            }
        }
        raw
    }
}

fn flush(text: &mut String, pieces: &mut Word) {
    if !text.is_empty() {
        pieces.push(Piece::Text(std::mem::take(text)));
    }
}

/// What is inside `${…}`.
fn braced(inside: &str) -> Piece {
    let computed = || Piece::Computed(format!("${{{inside}}}"));
    let name_len = inside
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(inside.len());
    let name = &inside[..name_len];
    if !is_name(name) {
        return computed();
    }
    let rest = &inside[name_len..];
    let (alt, default) = if let Some(word) = rest.strip_prefix(":-").or_else(|| rest.strip_prefix(":=")) {
        (false, word)
    } else if let Some(word) = rest.strip_prefix(":+") {
        (true, word)
    } else if let Some(word) = rest.strip_prefix('-').or_else(|| rest.strip_prefix('=')) {
        (false, word)
    } else if let Some(word) = rest.strip_prefix('+') {
        (true, word)
    } else if rest.is_empty() {
        return Piece::Var(name.into());
    } else {
        return computed();
    };
    Piece::Default {
        name: name.into(),
        word: word(default),
        alt,
    }
}

/// A condition that tests which shell runs it: `[ -n "$BASH_VERSION" ]` or `[ "${BASH-}" ]` holds in bash alone,
/// `[ -z "$ZSH_VERSION" ]` in any shell but zsh.
fn guard_of(dialect: Dialect, command: &[(Token, usize)]) -> Option<Guard> {
    if dialect != Dialect::Sh {
        return None;
    }
    let mut shell = None;
    let mut negated = false;
    for (token, _) in command {
        let Token::Word { pieces, raw, .. } = token else {
            continue;
        };
        negated |= raw == "-z" || raw == "!";
        for piece in pieces {
            let (Piece::Var(name) | Piece::Default { name, .. }) = piece else {
                continue;
            };
            shell = shell.or(match name.as_str() {
                "BASH" | "BASH_VERSION" => Some("bash"),
                "ZSH_NAME" | "ZSH_VERSION" => Some("zsh"),
                _ => None,
            });
        }
    }
    shell.map(|shell| Guard { shell, holds: !negated })
}

/// The file a test for a file names: `[ -f FILE ]`, `[[ -r FILE ]]`, `test -s FILE`.
fn file_test(command: &[(Token, usize)]) -> Option<Word> {
    let words = words(command);
    let texts: Vec<Option<String>> = words.iter().map(|word| literal(word)).collect();
    let (flag, file) = match (texts.as_slice(), words.as_slice()) {
        ([Some(open), Some(flag), _, Some(close)], [_, _, file, _])
            if (open == "[" && close == "]") || (open == "[[" && close == "]]") =>
        {
            (flag, file)
        }
        ([Some(test), Some(flag), _], [_, _, file]) if test == "test" => (flag, file),
        _ => return None,
    };
    matches!(flag.as_str(), "-e" | "-f" | "-r" | "-s").then(|| (*file).clone())
}

#[derive(Debug, Default, Clone)]
struct Chain {
    /// After `&&` or `||`, or in a pipeline.
    conditional: bool,
    guards: Vec<Guard>,
    /// The file a test for it names, when the chain is that test and `&&`: loading that file right after runs
    /// whenever there is a file to read (`[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"`).
    tested: Option<Word>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    If,
    Case,
    Loop,
    Function,
    /// `{ … }` and fish's `begin … end`: runs as written.
    Group,
    Subshell,
}

struct Block {
    kind: Kind,
    guard: Option<Guard>,
}

struct Parser {
    dialect: Dialect,
    stack: Vec<Block>,
    parsed: Parsed,
}

impl Parser {
    fn pop(&mut self, kinds: &[Kind]) {
        if self.stack.last().is_some_and(|block| kinds.contains(&block.kind)) {
            self.stack.pop();
        }
    }

    /// One command between separators: reserved words open and close blocks, and what remains may set something.
    fn command(&mut self, tokens: &[(Token, usize)], chain: &Chain) {
        let mut rest = tokens;
        let mut chain = chain.clone();
        while let Some(((first, _), after)) = rest.split_first() {
            if self.dialect == Dialect::Sh && self.stack.last().is_some_and(|block| block.kind == Kind::Case) {
                if first.keyword() == Some("esac") {
                    self.stack.pop();
                    rest = after;
                    continue;
                }
                // A `case` item's pattern: `*:"$HOME/bin":*)`.
                if let Some(close) = rest.iter().position(|(token, _)| *token == Token::Op(Op::Close)) {
                    rest = &rest[close + 1..];
                    continue;
                }
            }
            match first {
                Token::Op(Op::Open) => {
                    self.stack.push(Block {
                        kind: Kind::Subshell,
                        guard: None,
                    });
                    rest = after;
                    continue;
                }
                Token::Op(Op::Close) => {
                    self.pop(&[Kind::Subshell]);
                    rest = after;
                    continue;
                }
                _ => {}
            }
            let keyword = first.keyword();
            let opened = match (self.dialect, keyword) {
                (_, Some("if")) => Some(Kind::If),
                (Dialect::Sh, Some("case")) | (Dialect::Fish, Some("switch")) => Some(Kind::Case),
                (Dialect::Sh, Some("for" | "while" | "until" | "select")) | (Dialect::Fish, Some("for" | "while")) => {
                    Some(Kind::Loop)
                }
                _ => None,
            };
            if let Some(kind) = opened {
                let guard = (kind == Kind::If).then(|| guard_of(self.dialect, after)).flatten();
                self.stack.push(Block { kind, guard });
                // `case WORD in pattern) command`: the first item can follow on the same line.
                let body = (self.dialect == Dialect::Sh && kind == Kind::Case)
                    .then(|| after.iter().position(|(token, _)| token.keyword() == Some("in")))
                    .flatten();
                match body {
                    Some(at) => rest = &after[at + 1..],
                    None => return,
                }
                continue;
            }
            match (self.dialect, keyword) {
                (Dialect::Sh, Some("then" | "do" | "!" | "time"))
                | (Dialect::Fish, Some("not" | "command" | "builtin")) => {
                    rest = after;
                }
                (Dialect::Fish, Some("and" | "or")) => {
                    chain.conditional = true;
                    rest = after;
                }
                (Dialect::Sh, Some("elif")) => {
                    let guard = guard_of(self.dialect, after);
                    if let Some(block) = self.stack.last_mut().filter(|block| block.kind == Kind::If) {
                        block.guard = guard;
                    }
                    return;
                }
                (_, Some("else")) => {
                    if let Some(block) = self.stack.last_mut().filter(|block| block.kind == Kind::If) {
                        block.guard = block.guard.map(|guard| Guard {
                            holds: !guard.holds,
                            ..guard
                        });
                    }
                    // fish's `else if …`: a condition, like `elif`.
                    if self.dialect == Dialect::Fish && after.first().and_then(|(t, _)| t.keyword()) == Some("if") {
                        return;
                    }
                    rest = after;
                }
                (Dialect::Sh, Some("fi")) => {
                    self.pop(&[Kind::If]);
                    rest = after;
                }
                (Dialect::Sh, Some("done")) => {
                    self.pop(&[Kind::Loop]);
                    rest = after;
                }
                (Dialect::Sh, Some("{")) | (Dialect::Fish, Some("begin")) => {
                    self.stack.push(Block {
                        kind: Kind::Group,
                        guard: None,
                    });
                    rest = after;
                }
                (Dialect::Sh, Some("}")) => {
                    self.pop(&[Kind::Group]);
                    self.pop(&[Kind::Function]);
                    rest = after;
                }
                (Dialect::Fish, Some("end")) => {
                    self.stack.pop();
                    rest = after;
                }
                (Dialect::Fish, Some("case")) => return,
                (Dialect::Fish, Some("function")) => {
                    self.stack.push(Block {
                        kind: Kind::Function,
                        guard: None,
                    });
                    return;
                }
                (Dialect::Sh, Some("function")) => {
                    self.stack.push(Block {
                        kind: Kind::Function,
                        guard: None,
                    });
                    // `function name`, `function name()`, then usually `{`.
                    rest = after.get(1..).unwrap_or_default();
                    while rest
                        .first()
                        .is_some_and(|(t, _)| matches!(t, Token::Op(Op::Open | Op::Close)))
                    {
                        rest = &rest[1..];
                    }
                }
                _ if self.dialect == Dialect::Sh
                    && matches!(after, [(Token::Op(Op::Open), _), (Token::Op(Op::Close), _), ..])
                    && matches!(first, Token::Word { .. })
                    && !is_assignment_word(first) =>
                {
                    // `name() {`
                    self.stack.push(Block {
                        kind: Kind::Function,
                        guard: None,
                    });
                    rest = &after[2..];
                }
                _ => {
                    // Inside `( … )` the command ends at the `)`, which closes the subshell.
                    let close = self
                        .stack
                        .iter()
                        .any(|block| block.kind == Kind::Subshell)
                        .then(|| rest.iter().position(|(token, _)| *token == Token::Op(Op::Close)))
                        .flatten();
                    match close {
                        Some(close) => {
                            self.simple(&rest[..close], &chain);
                            rest = &rest[close..];
                        }
                        None => {
                            self.simple(rest, &chain);
                            return;
                        }
                    }
                }
            }
        }
    }

    /// A command with its reserved words taken off.
    fn simple(&mut self, tokens: &[(Token, usize)], chain: &Chain) {
        let Some((_, line)) = tokens.first() else {
            return;
        };
        let in_block = self.stack.iter().any(|block| block.kind != Kind::Group);
        let in_function = self.stack.iter().any(|block| block.kind == Kind::Function);
        let guards: Vec<Guard> = self
            .stack
            .iter()
            .filter_map(|block| block.guard)
            .chain(chain.guards.iter().copied())
            .collect();
        let actions = match self.dialect {
            Dialect::Sh => sh_actions(tokens),
            Dialect::Fish => fish_actions(tokens),
        };
        for action in actions {
            // Loading the file a test before `&&` named: it runs whenever that file is there to be read.
            let tested = matches!(&action, Action::Source(file) if chain.tested.as_ref() == Some(file));
            self.parsed.push(Statement {
                line: *line,
                conditional: in_block || (chain.conditional && !tested),
                in_function,
                guards: guards.clone(),
                action,
            });
        }
    }
}

fn is_assignment_word(token: &Token) -> bool {
    match token {
        Token::Word { pieces, .. } => assignment(pieces).is_some(),
        _ => false,
    }
}

/// `NAME=value` or `NAME+=value`: the name, whether it appends, and the value.
fn assignment(pieces: &Word) -> Option<(String, bool, Word)> {
    let Some(Piece::Text(first)) = pieces.first() else {
        return None;
    };
    let (name, value) = first.split_once('=')?;
    let (name, append) = match name.strip_suffix('+') {
        Some(name) => (name, true),
        None => (name, false),
    };
    if !is_name(name) {
        return None;
    }
    let mut word: Word = Vec::new();
    if !value.is_empty() {
        word.push(Piece::Text(value.into()));
    }
    word.extend(pieces[1..].iter().cloned());
    Some((name.into(), append, word))
}

/// `NAME=value` as a `Set`: `NAME+=value` adds to what the variable holds.
fn set(name: String, append: bool, value: Word, export: bool) -> Action {
    let value = if append {
        let mut joined = vec![Piece::Var(name.clone())];
        joined.extend(value);
        joined
    } else {
        value
    };
    Action::Set {
        name,
        value: vec![value],
        export,
    }
}

fn words(tokens: &[(Token, usize)]) -> Vec<&Word> {
    tokens
        .iter()
        .filter_map(|(token, _)| match token {
            Token::Word { pieces, .. } => Some(pieces),
            _ => None,
        })
        .collect()
}

fn sh_actions(tokens: &[(Token, usize)]) -> Vec<Action> {
    // zsh's `path=(… $path)` and `path+=(…)`: the array behind `PATH`.
    if let [(Token::Word { pieces, .. }, _), (Token::Op(Op::Open), _), rest @ ..] = tokens {
        let array = match literal(pieces).as_deref() {
            Some("path=") => Some(false),
            Some("path+=") => Some(true),
            _ => None,
        };
        if let Some(append) = array {
            let end = rest
                .iter()
                .position(|(token, _)| *token == Token::Op(Op::Close))
                .unwrap_or(rest.len());
            let elements: Vec<Word> = words(&rest[..end]).into_iter().map(zsh_path).collect();
            return vec![if append {
                Action::AddPath {
                    folders: elements,
                    append: true,
                }
            } else {
                Action::Set {
                    name: "PATH".into(),
                    value: elements,
                    export: true,
                }
            }];
        }
    }
    let words = words(tokens);
    let Some(first) = words.first() else {
        return Vec::new();
    };
    if assignment(first).is_some() {
        // Assignments alone set shell variables; before a command they are only that command's.
        let assignments: Vec<(String, bool, Word)> = words.iter().map_while(|word| assignment(word)).collect();
        if assignments.len() < words.len() {
            return Vec::new();
        }
        return assignments
            .into_iter()
            .map(|(name, append, value)| set(name, append, value, false))
            .collect();
    }
    let command = literal(first).unwrap_or_default();
    let args = &words[1..];
    match command.as_str() {
        "export" | "declare" | "typeset" | "readonly" | "integer" => {
            let mut export = command == "export";
            let mut actions = Vec::new();
            for arg in args {
                let flag = literal(arg).filter(|text| text.starts_with(['-', '+']));
                if let Some(flag) = flag {
                    if flag == "-n" || (flag.starts_with('-') && flag.contains(['f', 'F'])) {
                        return actions;
                    }
                    export |= flag.starts_with('-') && flag.contains('x');
                    continue;
                }
                match (assignment(arg), literal(arg)) {
                    (Some((name, append, value)), _) => actions.push(set(name, append, value, export)),
                    (None, Some(name)) if is_name(&name) => {
                        if export {
                            actions.push(Action::Export(name));
                        }
                    }
                    _ if export => actions.push(Action::Unknown),
                    _ => {}
                }
            }
            actions
        }
        "alias" => args
            .iter()
            .filter(|arg| literal(arg).is_none_or(|text| !text.starts_with('-')))
            .filter_map(|arg| alias(arg))
            .collect(),
        // With no file named, it reads what a process substitution printed (`source <(kubectl completion bash)`).
        "." | "source" => vec![match args.first() {
            Some(path) => Action::Source((*path).clone()),
            None => Action::Unknown,
        }],
        "eval" => vec![Action::Unknown],
        "set" => args
            .iter()
            .filter_map(|arg| literal(arg))
            .take_while(|flag| flag != "--")
            .filter(|flag| flag.starts_with(['-', '+']) && flag.contains('a') && !flag.starts_with("--"))
            .map(|flag| Action::AllExport(flag.starts_with('-')))
            .last()
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// zsh's `$path` is `$PATH` as an array.
fn zsh_path(word: &Word) -> Word {
    word.iter()
        .map(|piece| match piece {
            Piece::Var(name) if name == "path" => Piece::Var("PATH".into()),
            Piece::Computed(raw) if raw == "${path[@]}" => Piece::Var("PATH".into()),
            other => other.clone(),
        })
        .collect()
}

/// `name=value` as an alias; the name is everything before the first `=`.
fn alias(word: &Word) -> Option<Action> {
    let text = render(word);
    let (name, _) = text.split_once('=')?;
    let name = name.to_string();
    // The value as written after the `=`, without quotes: rendered from the pieces after it.
    let mut rest: Word = Vec::new();
    let mut seen = false;
    for piece in word {
        match piece {
            Piece::Text(text) | Piece::Quoted(text) if !seen => {
                if let Some((_, after)) = text.split_once('=') {
                    seen = true;
                    if !after.is_empty() {
                        rest.push(Piece::Text(after.into()));
                    }
                }
            }
            other if seen => rest.push(other.clone()),
            _ => {}
        }
    }
    (!name.is_empty()).then(|| Action::Alias {
        name,
        value: render(&rest),
    })
}

fn fish_actions(tokens: &[(Token, usize)]) -> Vec<Action> {
    let words = words(tokens);
    let Some(first) = words.first() else {
        return Vec::new();
    };
    let args = &words[1..];
    match literal(first).unwrap_or_default().as_str() {
        "set" => fish_set(args).into_iter().collect(),
        "fish_add_path" => {
            let mut append = false;
            let mut folders = Vec::new();
            for arg in args {
                match literal(arg).as_deref() {
                    Some("-a" | "--append") => append = true,
                    Some(flag) if flag.starts_with('-') => {}
                    _ => folders.push((*arg).clone()),
                }
            }
            vec![Action::AddPath { folders, append }]
        }
        "alias" => {
            let args: Vec<&&Word> = args
                .iter()
                .filter(|arg| literal(arg).is_none_or(|text| !text.starts_with('-')))
                .collect();
            match args.as_slice() {
                [one] => alias(one).into_iter().collect(),
                [name, value @ ..] => literal(name)
                    .map(|name| Action::Alias {
                        name,
                        value: value.iter().map(|word| render(word)).collect::<Vec<_>>().join(" "),
                    })
                    .into_iter()
                    .collect(),
                [] => Vec::new(),
            }
        }
        "abbr" => {
            let mut rest: Vec<&Word> = Vec::new();
            let mut skip_next = false;
            for arg in args {
                if std::mem::take(&mut skip_next) {
                    continue;
                }
                match literal(arg).as_deref() {
                    Some(
                        "-e" | "--erase" | "-l" | "--list" | "-s" | "--show" | "-q" | "--query" | "-r" | "--rename",
                    ) => {
                        return Vec::new();
                    }
                    Some("--position" | "-p" | "--regex" | "--function" | "-f" | "--set-cursor") => skip_next = true,
                    Some(flag) if flag.starts_with('-') => {}
                    _ => rest.push(*arg),
                }
            }
            match rest.split_first() {
                Some((name, value)) => literal(name)
                    .map(|name| Action::Alias {
                        name,
                        value: value.iter().map(|word| render(word)).collect::<Vec<_>>().join(" "),
                    })
                    .into_iter()
                    .collect(),
                None => Vec::new(),
            }
        }
        "export" => args
            .iter()
            .filter_map(|arg| assignment(arg))
            .map(|(name, append, value)| set(name, append, value, true))
            .collect(),
        "source" | "." => args
            .first()
            .map(|path| Action::Source((*path).clone()))
            .into_iter()
            .collect(),
        "eval" => vec![Action::Unknown],
        _ => Vec::new(),
    }
}

/// fish's `set [options] NAME values…`.
fn fish_set(args: &[&Word]) -> Option<Action> {
    let mut export = false;
    let mut append = false;
    let mut prepend = false;
    let mut rest = args;
    while let Some((arg, after)) = rest.split_first() {
        let Some(flag) = literal(arg).filter(|text| text.starts_with('-')) else {
            break;
        };
        rest = after;
        if flag == "--" {
            break;
        }
        let long = flag.strip_prefix("--");
        let has = |short: char, name: &str| match long {
            Some(long) => long == name,
            None => flag.contains(short),
        };
        if has('e', "erase") || has('q', "query") || has('n', "names") || has('S', "show") {
            return None;
        }
        export |= has('x', "export");
        export &= !has('u', "unexport");
        append |= has('a', "append");
        prepend |= has('p', "prepend");
    }
    let (name, values) = rest.split_first()?;
    let name = literal(name).filter(|name| is_name(name))?;
    let values: Vec<Word> = values.iter().map(|word| (*word).clone()).collect();
    if name == "fish_user_paths" {
        // fish puts these folders before the rest of `PATH`.
        let folders = values
            .into_iter()
            .filter(|word| !matches!(word.as_slice(), [Piece::Var(own)] if own == "fish_user_paths"))
            .collect();
        return Some(Action::AddPath { folders, append: false });
    }
    if name == "PATH" && (append || prepend) {
        return Some(Action::AddPath {
            folders: values,
            append,
        });
    }
    let value = if append || prepend {
        let own = vec![Piece::Var(name.clone())];
        if append {
            std::iter::once(own).chain(values).collect()
        } else {
            values.into_iter().chain(std::iter::once(own)).collect()
        }
    } else {
        values
    };
    Some(Action::Set {
        export: export || name == "PATH",
        name,
        value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Piece {
        Piece::Text(s.into())
    }

    fn quoted(s: &str) -> Piece {
        Piece::Quoted(s.into())
    }

    fn var(s: &str) -> Piece {
        Piece::Var(s.into())
    }

    /// `(line, conditional, action)` of each statement.
    fn statements(text: &str, dialect: Dialect) -> Vec<(usize, bool, Action)> {
        parse(text, dialect)
            .statements
            .into_iter()
            .map(|s| (s.line, s.conditional, s.action))
            .collect()
    }

    fn set(name: &str, value: Word, export: bool) -> Action {
        Action::Set {
            name: name.into(),
            value: vec![value],
            export,
        }
    }

    #[test]
    fn exports_assignments_and_aliases_keep_quotes_and_expansions_apart() {
        let found = statements(
            "export EDITOR=vim\n\
             export NVM_DIR=\"$HOME/.nvm\" PAGER='less -R'\n\
             HISTSIZE=1000\n\
             LANG=C make\n\
             alias ll='ls -alF' gs=\"git status\"\n\
             export PATH=~/bin:$PATH\n\
             export GOPATH\n",
            Dialect::Sh,
        );
        assert_eq!(
            found,
            [
                (1, false, set("EDITOR", vec![text("vim")], true)),
                (2, false, set("NVM_DIR", vec![var("HOME"), quoted("/.nvm")], true)),
                (2, false, set("PAGER", vec![quoted("less -R")], true)),
                (3, false, set("HISTSIZE", vec![text("1000")], false)),
                (
                    5,
                    false,
                    Action::Alias {
                        name: "ll".into(),
                        value: "ls -alF".into()
                    }
                ),
                (
                    5,
                    false,
                    Action::Alias {
                        name: "gs".into(),
                        value: "git status".into()
                    }
                ),
                (
                    6,
                    false,
                    set("PATH", vec![Piece::Home, text("/bin:"), var("PATH")], true)
                ),
                (7, false, Action::Export("GOPATH".into())),
            ],
            "`LANG=C make` sets LANG for make alone"
        );
    }

    #[test]
    fn lines_under_a_condition_in_a_function_or_after_and_are_conditional_but_loading_a_file_found_there_is_not() {
        let found = statements(
            "if [ -d \"$HOME/bin\" ] ; then\n    PATH=\"$HOME/bin:$PATH\"\nfi\n\
             [ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"  # This loads nvm\n\
             case \":${PATH}:\" in\n    *:\"$HOME/.cargo/bin\":*)\n        ;;\n    *)\n        export PATH=\"$HOME/.cargo/bin:$PATH\"\n        ;;\nesac\n\
             _add() {\n    export PATH=\"$PATH:$1\"\n}\n\
             export AFTER=1\n\
             [ -f ~/.a ] && . ~/.b\n\
             true && [ -f ~/.a ] && . ~/.a\n\
             test -r ~/.a && . ~/.a\n",
            Dialect::Sh,
        );
        let summary: Vec<(usize, bool)> = found
            .iter()
            .map(|(line, conditional, _)| (*line, *conditional))
            .collect();
        assert_eq!(
            summary,
            [
                (2, true),
                (4, false),
                (9, true),
                (13, true),
                (15, false),
                (16, true),
                (17, true),
                (18, false)
            ]
        );
        assert_eq!(
            found[1].2,
            Action::Source(vec![var("NVM_DIR"), quoted("/nvm.sh")]),
            "`\\.` is the `.` command"
        );
    }

    #[test]
    fn heredocs_comments_and_strings_set_nothing() {
        let found = statements(
            "cat <<EOF > /tmp/x\nexport INSIDE=1\nEOF\n\
             # export COMMENTED=1\n\
             echo 'export QUOTED=1'\n\
             export REAL=1 # export TRAILING=1\n",
            Dialect::Sh,
        );
        assert_eq!(found, [(6, false, set("REAL", vec![text("1")], true))]);
    }

    #[test]
    fn values_only_running_tells_are_kept_as_written() {
        let found = statements(
            "export LS_COLORS=$(dircolors -b)\nexport A=`date`\nexport B=\"${XDG_DATA_HOME:-$HOME/.local/share}/b\"\neval \"$(pyenv init -)\"\n",
            Dialect::Sh,
        );
        assert_eq!(
            found[0].2,
            set("LS_COLORS", vec![Piece::Computed("$(dircolors -b)".into())], true)
        );
        assert_eq!(found[1].2, set("A", vec![Piece::Computed("`date`".into())], true));
        assert_eq!(
            found[2].2,
            set(
                "B",
                vec![
                    Piece::Default {
                        name: "XDG_DATA_HOME".into(),
                        word: vec![var("HOME"), text("/.local/share")],
                        alt: false
                    },
                    quoted("/b")
                ],
                true
            )
        );
        assert_eq!(found[3].2, Action::Unknown);
    }

    #[test]
    fn a_shell_check_guards_what_it_wraps() {
        let parsed = parse(
            "if [ -n \"$BASH_VERSION\" ]; then\n    . \"$HOME/.bashrc\"\nelse\n    . \"$HOME/.shrc\"\nfi\n\
             [ -n \"$ZSH_VERSION\" ] && export ONLY_ZSH=1\n",
            Dialect::Sh,
        );
        let guards: Vec<Vec<Guard>> = parsed.statements.iter().map(|s| s.guards.clone()).collect();
        assert_eq!(
            guards,
            [
                vec![Guard {
                    shell: "bash",
                    holds: true
                }],
                vec![Guard {
                    shell: "bash",
                    holds: false
                }],
                vec![Guard {
                    shell: "zsh",
                    holds: true
                }],
            ]
        );
    }

    #[test]
    fn zsh_path_arrays_change_path() {
        let found = statements("path=($HOME/bin $path)\npath+=(/opt/x)\n", Dialect::Sh);
        assert_eq!(
            found.into_iter().map(|(_, _, action)| action).collect::<Vec<_>>(),
            [
                Action::Set {
                    name: "PATH".into(),
                    value: vec![vec![var("HOME"), text("/bin")], vec![var("PATH")]],
                    export: true
                },
                Action::AddPath {
                    folders: vec![vec![text("/opt/x")]],
                    append: true
                },
            ]
        );
    }

    #[test]
    fn secrets_mark_their_line() {
        let parsed = parse("export GITHUB_TOKEN=ghp_x PAGER=less\nexport EDITOR=vim\n", Dialect::Sh);
        assert_eq!(parsed.secret_lines, HashSet::from([1]));
    }

    #[test]
    fn fish_sets_paths_aliases_and_blocks() {
        let found = statements(
            "set -gx EDITOR nvim\n\
             set -x PATH $HOME/bin $PATH\n\
             fish_add_path -a /opt/tool/bin\n\
             set -U fish_user_paths ~/.local/bin $fish_user_paths\n\
             if status is-interactive\n    abbr -a gco git checkout\n    alias ll 'ls -l'\nend\n\
             set -q GOPATH; or set -gx GOPATH (go env GOPATH)\n\
             set counter 1\n",
            Dialect::Fish,
        );
        assert_eq!(
            found,
            [
                (1, false, set("EDITOR", vec![text("nvim")], true)),
                (
                    2,
                    false,
                    Action::Set {
                        name: "PATH".into(),
                        value: vec![vec![var("HOME"), text("/bin")], vec![var("PATH")]],
                        export: true
                    }
                ),
                (
                    3,
                    false,
                    Action::AddPath {
                        folders: vec![vec![text("/opt/tool/bin")]],
                        append: true
                    }
                ),
                (
                    4,
                    false,
                    Action::AddPath {
                        folders: vec![vec![Piece::Home, text("/.local/bin")]],
                        append: false
                    }
                ),
                (
                    6,
                    true,
                    Action::Alias {
                        name: "gco".into(),
                        value: "git checkout".into()
                    }
                ),
                (
                    7,
                    true,
                    Action::Alias {
                        name: "ll".into(),
                        value: "ls -l".into()
                    }
                ),
                (
                    9,
                    true,
                    set("GOPATH", vec![Piece::Computed("(go env GOPATH)".into())], true)
                ),
                (10, false, set("counter", vec![text("1")], false)),
            ]
        );
    }
}
