const KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "do", "done", "while", "until", "for", "case", "esac", "in", "{", "}", "(",
    ")", "!", "time", "exec",
];
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish", "pwsh", "powershell"];
const WRAPPERS: &[&str] = &["env", "nice", "ionice", "nohup", "stdbuf", "time", "timeout", "command"];

pub fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        let mut bytes = name.bytes();
        bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
            && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

pub fn strip_wrappers<'a>(mut words: &'a [&'a str]) -> &'a [&'a str] {
    for _ in 0..8 {
        while let [first, rest @ ..] = words {
            if !KEYWORDS.contains(first) {
                break;
            }
            words = rest;
        }
        while let [first, rest @ ..] = words {
            if !assignment(first) {
                break;
            }
            words = rest;
        }
        let [first, rest @ ..] = words else { break };
        let program = basename(first);
        if !WRAPPERS.contains(&program) {
            break;
        }
        words = rest;
        while let [flag, rest @ ..] = words {
            if !flag.starts_with('-') {
                break;
            }
            words = rest;
        }
        if let [duration, rest @ ..] = words
            && program == "timeout"
            && duration.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            words = rest;
        }
    }
    words
}

fn dynamic(script: &str) -> bool {
    let mut quote = None;
    let mut chars = script.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\\' if quote != Some('\'') => {
                chars.next();
            }
            '\'' | '"' if quote.is_none() => quote = Some(character),
            '\'' | '"' if quote == Some(character) => quote = None,
            '`' if quote != Some('\'') => return true,
            '$' | '<' | '>' if quote != Some('\'') && chars.peek() == Some(&'(') => return true,
            _ => {}
        }
    }
    quote.is_some()
}

pub fn split_commands(argv: &[&str]) -> (Vec<Vec<String>>, bool) {
    let stripped = strip_wrappers(argv);
    let shell = SHELLS.contains(&basename(stripped.first().copied().unwrap_or_default()));
    let flag = stripped.iter().position(|word| matches!(*word, "-c" | "-Command"));
    let line;
    let script = if let Some(index) = flag.filter(|_| shell) {
        stripped.get(index + 1).copied()
    } else if stripped.iter().any(|word| word.contains([';', '|', '&'])) {
        line = stripped.join(" ");
        Some(line.as_str())
    } else {
        None
    };

    if let Some(script) = script {
        let mut commands = tokenize(script);
        if dynamic(script) {
            commands.push(vec!["(dynamic-shell-syntax)".into()]);
            return (commands, true);
        }
        if !commands.is_empty() {
            return (commands, false);
        }
    }
    (vec![stripped.iter().map(|word| (*word).into()).collect()], false)
}

#[derive(Default)]
struct Tokens {
    commands: Vec<Vec<String>>,
    command: Vec<String>,
    word: String,
}

impl Tokens {
    fn end_word(&mut self) {
        if !self.word.is_empty() {
            self.command.push(std::mem::take(&mut self.word));
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        if !self.command.is_empty() {
            self.commands.push(std::mem::take(&mut self.command));
        }
    }
}

pub fn tokenize(script: &str) -> Vec<Vec<String>> {
    let mut tokens = Tokens::default();
    let mut quote = None;
    let mut chars = script.chars().peekable();
    while let Some(character) = chars.next() {
        if let Some(delimiter) = quote {
            match character {
                '\\' if delimiter == '"' && chars.peek().is_some() => tokens.word.extend(chars.next()),
                character if character == delimiter => quote = None,
                _ => tokens.word.push(character),
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '\\' if chars.peek().is_some() => tokens.word.extend(chars.next()),
            ' ' | '\t' | '(' | ')' | '{' | '}' => tokens.end_word(),
            '\n' | ';' | '|' | '&' => {
                if matches!(character, '|' | '&') {
                    chars.next_if_eq(&character);
                }
                tokens.end_command();
            }
            '>' => {
                tokens.end_word();
                let redirect = if chars.next_if_eq(&'>').is_some() { ">>" } else { ">" };
                tokens.command.push(redirect.into());
            }
            _ => tokens.word.push(character),
        }
    }
    tokens.end_command();
    tokens.commands
}
