//! Masks the secret shapes purple knows before a command reaches the audit
//! log. Best effort: a secret in any other shape passes through. Every
//! other character of the command stays as it was.

const MASK: &str = "***";
/// Assignments whose value is masked.
const SECRET_KEYS: [&str; 9] = [
    "password=",
    "passwd=",
    "token=",
    "secret=",
    "secret_key=",
    "access_key=",
    "api_key=",
    "api-key=",
    "apikey=",
];
/// Flags whose value is the next word.
const SECRET_FLAGS: [&str; 6] = [
    "--password",
    "--passwd",
    "--token",
    "--secret",
    "--api-key",
    "--apikey",
];
/// Programs that take the password glued to `-p`, as in `-phunter2`.
const GLUED_PASSWORD_PROGRAMS: [&str; 4] = ["mysql", "mysqldump", "mysqladmin", "mariadb"];
const PASSWORD_FLAG: &str = "-p";
/// `sshpass -p <password>` takes it as the next word or glued.
const SSHPASS: &str = "sshpass";
/// `curl -u user:password`: the part behind the colon is masked.
const CURL: &str = "curl";
const CURL_USER_FLAGS: [&str; 2] = ["-u", "--user"];
/// A header whose value is masked.
const AUTH_HEADER: &str = "authorization:";
/// The scheme words that stand between the header and its secret.
const AUTH_SCHEMES: [&str; 4] = ["bearer", "basic", "token", "digest"];
/// `sudo` in front of a program is skipped when the program is named.
const ROOT_WRAPPER: &str = "sudo";
/// Characters that end a word outside quotes, next to whitespace.
const OPERATORS: &str = ";&|<>()";
/// The operators after which a new command starts.
const COMMAND_STARTS: &str = ";&|(";
/// Where a secret inside quotes ends: a command separator or the start of
/// an expansion.
const QUOTED_VALUE_ENDS: &str = ";&|$";
/// The options of `sshpass` that take a value of their own.
const SSHPASS_VALUE_FLAGS: [&str; 3] = ["-f", "-d", "-P"];
const QUOTES: &str = "\"'";
const DOUBLE_QUOTE: char = '"';
const ESCAPE: char = '\\';

/// One stretch of a command line.
enum Piece<'a> {
    Space(&'a str),
    Operator(&'a str),
    /// A word with its quotes. A quoted part may hold whitespace.
    Word(&'a str),
}

/// What the next word holds.
#[derive(Clone, Copy)]
enum Awaits {
    Secret,
    /// The form `user:password`.
    UserAndPassword,
    /// A scheme word such as `Bearer`, with the secret behind it.
    AuthScheme,
    /// The value of an option that holds no secret. It stays as it is.
    Plain,
}

fn is_operator(c: char) -> bool {
    OPERATORS.contains(c)
}

fn is_quote(c: char) -> bool {
    QUOTES.contains(c)
}

/// True for a character that ends a secret inside quotes: there the text
/// may be a command line of its own, as in `sh -c '...'`.
fn ends_quoted_value(c: char) -> bool {
    QUOTED_VALUE_ENDS.contains(c)
}

/// How many bytes at the start of `text` hold characters that `fits`.
fn run_len(text: &str, fits: impl Fn(char) -> bool) -> usize {
    text.find(|c: char| !fits(c)).unwrap_or(text.len())
}

/// The length of the word at the start of `text`. Quotes keep whitespace
/// and operators inside the word. A quote that never closes is read as a
/// plain character, so one stray quote cannot swallow the rest.
fn word_len(text: &str) -> usize {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(open) if c == open => quote = None,
            Some(DOUBLE_QUOTE) if c == ESCAPE => escaped = true,
            Some(_) => {}
            None if c.is_whitespace() || is_operator(c) => return at,
            None if is_quote(c) => quote = Some(c),
            None if c == ESCAPE => escaped = true,
            None => {}
        }
    }
    if quote.is_some() {
        return run_len(text, |c| !c.is_whitespace() && !is_operator(c));
    }
    text.len()
}

/// Splits `command` into whitespace, operators and words. Joined again the
/// pieces give the command back as it was.
fn pieces(command: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = command;
    while let Some(first) = rest.chars().next() {
        let (piece, after) = if first.is_whitespace() {
            let (text, after) = rest.split_at(run_len(rest, char::is_whitespace));
            (Piece::Space(text), after)
        } else if is_operator(first) {
            let (text, after) = rest.split_at(run_len(rest, is_operator));
            (Piece::Operator(text), after)
        } else {
            // A word is never empty: its first character is part of it.
            let len = word_len(rest).max(first.len_utf8());
            let (text, after) = rest.split_at(len);
            (Piece::Word(text), after)
        };
        out.push(piece);
        rest = after;
    }
    out
}

/// The quote around `word` when the whole word is one quoted string.
fn whole_quote(word: &str) -> Option<char> {
    let quote = word.chars().next().filter(|c| is_quote(*c))?;
    let inner = word.strip_prefix(quote)?.strip_suffix(quote)?;
    (!inner.contains(quote)).then_some(quote)
}

/// A secret word, masked. Quotes around the whole word stay.
fn masked_word(word: &str) -> String {
    match whole_quote(word) {
        Some(quote) => format!("{quote}{MASK}{quote}"),
        None => MASK.to_string(),
    }
}

/// `user:password` with the password masked. `None` without a colon.
fn masked_user_word(word: &str) -> Option<String> {
    let quote = whole_quote(word);
    let inner = match quote {
        Some(quote) => word.strip_prefix(quote)?.strip_suffix(quote)?,
        None => word,
    };
    let (user, rest) = inner.split_once(':')?;
    // An address such as `http://host:8080` is no user name.
    if user.contains('/') || rest.starts_with("//") {
        return None;
    }
    let edge = quote.map(String::from).unwrap_or_default();
    Some(format!("{edge}{user}:{MASK}{edge}"))
}

/// The end of a value that starts at `from` inside `word` and what to show
/// for it. `quote` is the quote the value sits in. Nothing is shown for an
/// empty value.
fn value_at(word: &str, from: usize, quote: Option<char>) -> (usize, String) {
    let tail = word.get(from..).unwrap_or_default();
    let shown = |end: usize| {
        if end > from {
            MASK.to_string()
        } else {
            String::new()
        }
    };
    if let Some(open) = quote {
        let len = run_len(tail, |c| {
            c != open && !c.is_whitespace() && !ends_quoted_value(c)
        });
        return (from + len, shown(from + len));
    }
    let own = tail.chars().next().filter(|c| is_quote(*c));
    let Some(own) = own else {
        let len = run_len(tail, |c| !is_quote(c));
        return (from + len, shown(from + len));
    };
    let body = from + own.len_utf8();
    let inside = word.get(body..).unwrap_or_default();
    match inside.find(own) {
        Some(close) => (body + close + own.len_utf8(), format!("{own}{MASK}{own}")),
        None => (word.len(), format!("{own}{MASK}")),
    }
}

/// Masks the assignments and the auth header inside one word.
fn mask_inside(word: &str) -> String {
    // ASCII lowercasing keeps every byte offset in place.
    let lower = word.to_ascii_lowercase();
    let mut out = String::with_capacity(word.len());
    let mut quote: Option<char> = None;
    let mut at = 0;
    while let Some(c) = word.get(at..).and_then(|rest| rest.chars().next()) {
        let ahead = lower.get(at..).unwrap_or_default();
        if let Some(key) = SECRET_KEYS.iter().find(|key| ahead.starts_with(**key)) {
            let from = at + key.len();
            out.push_str(word.get(at..from).unwrap_or_default());
            let (end, shown) = value_at(word, from, quote);
            out.push_str(&shown);
            at = end;
            continue;
        }
        if ahead.starts_with(AUTH_HEADER) {
            let after_header = at + AUTH_HEADER.len();
            let gap = run_len(word.get(after_header..).unwrap_or_default(), |c| c == ' ');
            let from = after_header + gap;
            out.push_str(word.get(at..from).unwrap_or_default());
            let tail = word.get(from..).unwrap_or_default();
            let len = match quote {
                Some(open) => run_len(tail, |c| c != open && !ends_quoted_value(c)),
                None => run_len(tail, |c| !is_quote(c)),
            };
            if len > 0 {
                out.push_str(MASK);
            }
            at = from + len;
            continue;
        }
        match quote {
            Some(open) if c == open => quote = None,
            None if is_quote(c) => quote = Some(c),
            _ => {}
        }
        out.push(c);
        at += c.len_utf8();
    }
    out
}

/// The name a word runs as: its last path part, in lowercase.
fn program_name(word: &str) -> String {
    word.rsplit('/').next().unwrap_or(word).to_ascii_lowercase()
}

/// True for a `NAME=value` word in front of a program.
fn is_assignment(word: &str) -> bool {
    !word.starts_with('-') && word.contains('=')
}

/// True for a password glued to its flag, as in `-phunter2`.
fn is_glued_password(word: &str) -> bool {
    word.starts_with(PASSWORD_FLAG) && word.len() > PASSWORD_FLAG.len() && !word.starts_with("--")
}

/// The character that opens and closes a command substitution.
const BACKTICK: char = '`';
const SINGLE_QUOTE: char = '\'';

/// True when `word` holds a backtick the shell acts on. Inside single
/// quotes a backtick is plain text.
fn runs_a_command(word: &str) -> bool {
    let mut in_single = false;
    for c in word.chars() {
        match c {
            SINGLE_QUOTE => in_single = !in_single,
            BACKTICK if !in_single => return true,
            _ => {}
        }
    }
    false
}

/// Masks the secret shapes purple knows in `command`.
pub(crate) fn mask_secrets(command: &str) -> String {
    let mut out = String::with_capacity(command.len());
    // The program of the command being read, once its first word is seen.
    let mut program: Option<String> = None;
    let mut at_head = true;
    // True while the options of `sshpass` itself are read. The first word
    // that is no option is the program it wraps.
    let mut in_sshpass_options = false;
    let mut awaits: Option<Awaits> = None;
    for piece in pieces(command) {
        let word = match piece {
            Piece::Space(text) => {
                out.push_str(text);
                // A line break starts a new command.
                if text.contains('\n') {
                    at_head = true;
                    program = None;
                    awaits = None;
                    in_sshpass_options = false;
                }
                continue;
            }
            // No value reaches across an operator.
            Piece::Operator(text) => {
                out.push_str(text);
                awaits = None;
                if text.chars().any(|c| COMMAND_STARTS.contains(c)) {
                    at_head = true;
                    program = None;
                    in_sshpass_options = false;
                }
                continue;
            }
            Piece::Word(word) => word,
        };
        // A word that runs a command is logged as it is: a mask would hide
        // what ran.
        if runs_a_command(word) {
            awaits = None;
            at_head = false;
            out.push_str(word);
            continue;
        }
        let lower = word.to_ascii_lowercase();
        // A word that starts with a dash is an option, never a value. One
        // that starts with a dollar sign names a secret and does not hold it.
        let is_option = word.starts_with('-') || word.starts_with('$');
        match awaits.take() {
            Some(Awaits::Secret) if !is_option => {
                out.push_str(&masked_word(word));
                continue;
            }
            Some(Awaits::UserAndPassword) if !is_option => {
                let shown = masked_user_word(word).unwrap_or_else(|| mask_inside(word));
                out.push_str(&shown);
                continue;
            }
            Some(Awaits::AuthScheme) if AUTH_SCHEMES.contains(&lower.as_str()) => {
                awaits = Some(Awaits::Secret);
                out.push_str(word);
                continue;
            }
            Some(Awaits::Plain) => {
                out.push_str(word);
                continue;
            }
            _ => {}
        }
        if at_head && word != ROOT_WRAPPER && !is_assignment(word) {
            program = Some(program_name(word));
            at_head = false;
            in_sshpass_options = program.as_deref() == Some(SSHPASS);
        } else if in_sshpass_options && !is_option {
            program = Some(program_name(word));
            in_sshpass_options = false;
        }
        let runs = |name: &str| program.as_deref() == Some(name);
        let glued_program = GLUED_PASSWORD_PROGRAMS.iter().any(|name| runs(name));
        if SECRET_FLAGS.contains(&lower.as_str()) {
            awaits = Some(Awaits::Secret);
        } else if runs(CURL) && CURL_USER_FLAGS.contains(&word) {
            awaits = Some(Awaits::UserAndPassword);
        } else if lower == AUTH_HEADER {
            awaits = Some(Awaits::AuthScheme);
        } else if in_sshpass_options && word == PASSWORD_FLAG {
            awaits = Some(Awaits::Secret);
        } else if in_sshpass_options && SSHPASS_VALUE_FLAGS.contains(&word) {
            awaits = Some(Awaits::Plain);
        } else if is_glued_password(word) && (glued_program || in_sshpass_options) {
            out.push_str(PASSWORD_FLAG);
            out.push_str(MASK);
            continue;
        } else {
            out.push_str(&mask_inside(word));
            continue;
        }
        out.push_str(word);
    }
    out
}
