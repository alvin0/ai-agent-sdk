//! JSON transport for JavaScript strings, including isolated UTF-16 surrogates.
//! Reserve a private-use range internally and quote literal occurrences in that range.

use std::{borrow::Cow, fmt::Write};

const SURROGATE: u32 = 0xf_0000;
// All surrogate tags and the quote marker begin with this UTF-8 byte.
const TAG_LEAD_BYTE: u8 = 0xf3;
const QUOTE: char = '\u{f0800}';

fn surrogate(character: char) -> Option<u16> {
    let offset = u16::try_from((character as u32).checked_sub(SURROGATE)?).ok()?;
    (offset < 0x800).then(|| 0xd800 + offset)
}

fn represent(unit: u16) -> Option<char> {
    char::from_u32(SURROGATE + u32::from(unit) - 0xd800)
}

fn escaped_unit(text: &str) -> Option<u16> {
    u16::from_str_radix(text.strip_prefix("\\u")?.get(..4)?, 16).ok()
}

fn quote(character: char, output: &mut String) {
    if character == QUOTE || surrogate(character).is_some() {
        output.push(QUOTE);
    }
    output.push(character);
}

fn encode_escape<'a>(remaining: &'a str, output: &mut String) -> &'a str {
    let Some(unit @ 0xd800..=0xdfff) = escaped_unit(remaining) else {
        let mut characters = remaining.chars();
        output.extend(characters.by_ref().take(2));
        return characters.as_str();
    };
    let rest = remaining.get(6..).unwrap_or_default();
    if unit < 0xdc00
        && let Some(low @ 0xdc00..=0xdfff) = escaped_unit(rest)
        && let Some(character) = char::decode_utf16([unit, low]).next().and_then(Result::ok)
    {
        quote(character, output);
        return rest.get(6..).unwrap_or_default();
    }
    output.extend(represent(unit));
    rest
}

pub fn into_rust(input: &str) -> Cow<'_, str> {
    if !input.as_bytes().contains(&TAG_LEAD_BYTE) && !input.contains("\\u") {
        return Cow::Borrowed(input);
    }
    let mut encoded = String::with_capacity(input.len());
    let mut remaining = input;
    while let Some(character) = remaining.chars().next() {
        if character == '\\' {
            remaining = encode_escape(remaining, &mut encoded);
        } else {
            quote(character, &mut encoded);
            remaining = remaining.get(character.len_utf8()..).unwrap_or_default();
        }
    }
    Cow::Owned(encoded)
}

pub fn into_js(input: String) -> String {
    if !input.as_bytes().contains(&TAG_LEAD_BYTE) {
        return input;
    }
    let mut decoded = String::with_capacity(input.len());
    let mut characters = input.chars();
    while let Some(character) = characters.next() {
        if character == QUOTE {
            decoded.extend(characters.next());
        } else if let Some(unit) = surrogate(character) {
            let _ = write!(decoded, "\\u{unit:04x}");
        } else {
            decoded.push(character);
        }
    }
    decoded
}

fn units(first: char, characters: &mut std::str::Chars<'_>) -> (char, usize) {
    if first == QUOTE {
        let character = characters.next().unwrap_or(first);
        (character, character.len_utf16())
    } else if surrogate(first).is_some() {
        (first, 1)
    } else {
        (first, first.len_utf16())
    }
}

pub fn utf16_len(input: &str) -> usize {
    let mut length = 0;
    let mut characters = input.chars();
    while let Some(first) = characters.next() {
        length += units(first, &mut characters).1;
    }
    length
}

pub fn utf16_suffix(input: &str, mut skip: usize) -> String {
    let mut characters = input.chars();
    while skip > 0 {
        let Some(first) = characters.next() else { break };
        let (character, width) = units(first, &mut characters);
        if width > skip {
            let mut buffer = [0; 2];
            if let [_, low] = character.encode_utf16(&mut buffer) {
                return represent(*low).into_iter().chain(characters).collect();
            }
        }
        skip = skip.saturating_sub(width);
    }
    characters.as_str().to_owned()
}

pub fn utf16_prefix(input: &str, mut length: usize) -> String {
    let mut output = String::new();
    let mut characters = input.chars();
    while length > 0 {
        let Some(first) = characters.next() else { break };
        let (character, width) = units(first, &mut characters);
        if width > length {
            let [high, ..] = *character.encode_utf16(&mut [0; 2]) else {
                break;
            };
            output.extend(represent(high));
            break;
        }
        output.push(first);
        if first == QUOTE {
            output.push(character);
        }
        length -= width;
    }
    output
}
