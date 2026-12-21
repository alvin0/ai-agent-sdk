use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::mem::discriminant;

const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 131_072;

#[derive(Debug, PartialEq)]
pub(super) enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String { token: u32, length: u32 },
    Array(Vec<Self>),
    Object(BTreeMap<u32, Self>),
    CanonicalLiteral(u32),
    CanonicalValue(u32, Box<Self>),
}

// Only finite numbers enter a tree. Canonical JSON treats both zero signs alike.
impl Eq for Json {}

impl Hash for Json {
    fn hash<H: Hasher>(&self, state: &mut H) {
        discriminant(self).hash(state);
        match self {
            Self::Null => {}
            Self::Bool(value) => value.hash(state),
            Self::Number(value) => {
                let bits = if *value == 0.0 { 0 } else { value.to_bits() };
                bits.hash(state);
            }
            Self::String { token, length } => {
                token.hash(state);
                length.hash(state);
            }
            Self::Array(items) => items.hash(state),
            Self::Object(fields) => fields.hash(state),
            Self::CanonicalLiteral(token) | Self::CanonicalValue(token, _) => token.hash(state),
        }
    }
}

pub(super) fn read(words: &[f64]) -> Option<Json> {
    let mut reader = Reader { words, nodes: 0 };
    let tree = reader.node(0)?;
    reader.words.is_empty().then_some(tree)
}

struct Reader<'a> {
    words: &'a [f64],
    nodes: usize,
}

impl Reader<'_> {
    fn word(&mut self) -> Option<f64> {
        let (word, remaining) = self.words.split_first()?;
        self.words = remaining;
        Some(*word)
    }

    fn node(&mut self, depth: usize) -> Option<Json> {
        self.nodes += 1;
        if depth > MAX_DEPTH || self.nodes > MAX_NODES {
            return None;
        }
        match self.word()? {
            0.0 => Some(Json::Null),
            1.0 => Some(Json::Bool(false)),
            2.0 => Some(Json::Bool(true)),
            3.0 => self.word().filter(|value| value.is_finite()).map(Json::Number),
            4.0 => Some(Json::String {
                token: self.token()?,
                length: integer(self.word()?)?,
            }),
            5.0 => self.array(depth + 1),
            6.0 => self.object(depth + 1),
            7.0 => self.token().map(Json::CanonicalLiteral),
            8.0 => Some(Json::CanonicalValue(self.token()?, Box::new(self.node(depth + 1)?))),
            _ => None,
        }
    }

    fn token(&mut self) -> Option<u32> {
        integer(self.word()?).filter(|token| *token != 0)
    }

    fn array(&mut self, depth: usize) -> Option<Json> {
        let length = integer(self.word()?)?;
        (0..length)
            .map(|_| self.node(depth))
            .collect::<Option<Vec<_>>>()
            .map(Json::Array)
    }

    fn object(&mut self, depth: usize) -> Option<Json> {
        let length = integer(self.word()?)?;
        let mut fields = BTreeMap::new();
        for _ in 0..length {
            if fields.insert(self.token()?, self.node(depth)?).is_some() {
                return None;
            }
        }
        Some(Json::Object(fields))
    }
}

/// Validate the exact integer domain before narrowing bridge metadata.
fn integer(value: f64) -> Option<u32> {
    if !(0.0..=f64::from(u32::MAX)).contains(&value) || value.fract() != 0.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "range and integrality checked above"
    )]
    let value = value as u32;
    Some(value)
}
