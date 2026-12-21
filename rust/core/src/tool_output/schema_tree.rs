//! Captured output schema validation without transferring host string payloads.

pub(crate) mod captured;
mod json;

use super::schema::{OutputSchemaValidator, Verdict};
use json::Json;
use std::collections::{BTreeMap, HashSet};
use std::hash::Hash;

const TYPE: u32 = 1;
const PROPERTIES: u32 = 2;
const REQUIRED: u32 = 3;
const ADDITIONAL: u32 = 4;
const ITEMS: u32 = 5;
const ENUM: u32 = 6;
const CONST: u32 = 7;
const MINIMUM: u32 = 8;
const MAXIMUM: u32 = 9;
const MIN_LENGTH: u32 = 10;
const MAX_LENGTH: u32 = 11;
const MIN_ITEMS: u32 = 12;
const MAX_ITEMS: u32 = 13;
const OBJECT: u32 = 14;
const ARRAY: u32 = 15;
const STRING: u32 = 16;
const NUMBER: u32 = 17;
const INTEGER: u32 = 18;
const BOOLEAN: u32 = 19;
const NULL: u32 = 20;
const FIRST_ANNOTATION: u32 = 21;
const LAST_ANNOTATION: u32 = 30;

type Fields = BTreeMap<u32, Json>;

/// Validate one detached schema and value. Both preorder trees share string
/// tokens and reserve tokens 1..=30 for the schema vocabulary. A string's
/// code-point count is supplied separately from its identity. Results contain
/// no payloads, and the validator retains neither tree.
#[must_use]
pub fn validate(schema: &[f64], value: &[f64]) -> Verdict {
    let Some(schema) = json::read(schema).filter(supported) else {
        return Verdict::Unsupported;
    };
    let Some(value) = json::read(value) else {
        return Verdict::Unsupported;
    };
    match visit(&schema, &value, &mut 0) {
        Some(true) => Verdict::Valid,
        Some(false) => Verdict::Invalid,
        None => Verdict::Unsupported,
    }
}

pub fn supports(words: &[f64]) -> bool {
    json::read(words).is_some_and(|schema| supported(&schema))
}

fn supported(node: &Json) -> bool {
    match node {
        Json::Bool(_) => true,
        Json::Object(fields) => fields.iter().all(|(&key, value)| supported_field(key, value)),
        _ => false,
    }
}

fn supported_field(key: u32, value: &Json) -> bool {
    match key {
        CONST | FIRST_ANNOTATION..=LAST_ANNOTATION => true,
        TYPE => supported_type(value),
        PROPERTIES => matches!(value, Json::Object(children) if children.values().all(supported)),
        REQUIRED => matches!(value, Json::Array(children)
            if children.iter().all(|child| matches!(child, Json::String { .. })) && distinct(children)),
        ADDITIONAL | ITEMS => supported(value),
        ENUM => matches!(value, Json::Array(children) if !children.is_empty() && distinct(children)),
        MINIMUM | MAXIMUM => matches!(value, Json::Number(_)),
        MIN_LENGTH..=MAX_ITEMS => matches!(value, Json::Number(bound) if *bound >= 0.0 && bound.fract() == 0.0),
        _ => false,
    }
}

fn supported_type(value: &Json) -> bool {
    match value {
        Json::String { token, .. } => (OBJECT..=NULL).contains(token),
        Json::Array(types) => {
            !types.is_empty()
                && types
                    .iter()
                    .all(|value| matches!(value, Json::String { token, .. } if (OBJECT..=NULL).contains(token)))
                && distinct(types)
        }
        _ => false,
    }
}

fn distinct<T: Eq + Hash>(values: &[T]) -> bool {
    let mut seen = HashSet::new();
    values.iter().all(|value| seen.insert(value))
}

fn visit(schema: &Json, data: &Json, visits: &mut u32) -> Option<bool> {
    *visits += 1;
    if *visits > OutputSchemaValidator::visit_limit() {
        return None;
    }
    let fields = match schema {
        Json::Bool(valid) => return Some(*valid),
        Json::Object(fields) => fields,
        _ => return None,
    };
    let scalar = scalar_constraints(fields, data);
    let nested = match shape(data) {
        Json::Array(items) => check_items(fields, items, visits)?,
        Json::Object(properties) => check_properties(fields, properties, visits)?,
        _ => true,
    };
    Some(scalar && nested)
}

fn scalar_constraints(fields: &Fields, data: &Json) -> bool {
    let shape = shape(data);
    let type_matches = fields.get(&TYPE).is_none_or(|declared| match declared {
        Json::Array(types) => types.iter().any(|kind| matches_type(kind, shape)),
        kind => matches_type(kind, shape),
    });
    let constant = fields.get(&CONST).is_none_or(|literal| equals_literal(literal, data));
    let enum_matches = fields.get(&ENUM).is_none_or(|choices| match choices {
        Json::Array(literals) => literals.iter().any(|literal| equals_literal(literal, data)),
        _ => false,
    });
    let bounds = match shape {
        Json::Number(value) => in_range(fields, *value, MINIMUM, MAXIMUM),
        Json::String { length, .. } => in_range(fields, f64::from(*length), MIN_LENGTH, MAX_LENGTH),
        _ => true,
    };
    type_matches && constant && enum_matches && bounds
}

fn shape(value: &Json) -> &Json {
    match value {
        Json::CanonicalValue(_, inner) => inner,
        value => value,
    }
}

fn equals_literal(literal: &Json, value: &Json) -> bool {
    match (literal, value) {
        (Json::CanonicalLiteral(expected), Json::CanonicalValue(actual, _)) => expected == actual,
        _ => literal == value,
    }
}

fn matches_type(kind: &Json, data: &Json) -> bool {
    let Json::String { token, .. } = kind else { return false };
    match (*token, data) {
        (OBJECT, Json::Object(_))
        | (ARRAY, Json::Array(_))
        | (STRING, Json::String { .. })
        | (NUMBER, Json::Number(_))
        | (BOOLEAN, Json::Bool(_))
        | (NULL, Json::Null) => true,
        (INTEGER, Json::Number(value)) => value.fract() == 0.0,
        _ => false,
    }
}

fn in_range(fields: &Fields, value: f64, min: u32, max: u32) -> bool {
    !matches!(fields.get(&min), Some(Json::Number(bound)) if value < *bound)
        && !matches!(fields.get(&max), Some(Json::Number(bound)) if value > *bound)
}

fn check_items(fields: &Fields, items: &[Json], visits: &mut u32) -> Option<bool> {
    let count = u32::try_from(items.len()).ok()?;
    let mut valid = in_range(fields, f64::from(count), MIN_ITEMS, MAX_ITEMS);
    if let Some(schema) = fields.get(&ITEMS) {
        // An invalid item must not hide later visit exhaustion.
        for item in items {
            valid &= visit(schema, item, visits)?;
        }
    }
    Some(valid)
}

fn check_properties(fields: &Fields, data: &Fields, visits: &mut u32) -> Option<bool> {
    let mut valid = fields.get(&REQUIRED).is_none_or(|required| match required {
        Json::Array(keys) => keys
            .iter()
            .all(|key| matches!(key, Json::String { token, .. } if data.contains_key(token))),
        _ => false,
    });
    let properties = match fields.get(&PROPERTIES) {
        Some(Json::Object(properties)) => Some(properties),
        _ => None,
    };
    let additional = fields.get(&ADDITIONAL);
    for (key, value) in data {
        let schema = properties.and_then(|properties| properties.get(key)).or(additional);
        if let Some(schema) = schema {
            valid &= visit(schema, value, visits)?;
        }
    }
    Some(valid)
}

#[cfg(test)]
mod tests {
    use super::{Verdict, validate};

    #[test]
    fn traverses_typed_properties_and_additional_rules() {
        let object = [
            6., 4., 1., 4., 14., 6., 2., 6., 1., 31., 6., 1., 8., 3., 0., 3., 5., 1., 4., 31., 1., 4., 1.,
        ];
        assert_eq!(validate(&object, &[6., 1., 31., 3., 2.]), Verdict::Valid);
        assert_eq!(validate(&object, &[6., 1., 31., 3., -2.]), Verdict::Invalid);
        assert_eq!(validate(&object, &[6., 0.]), Verdict::Invalid);
        assert_eq!(validate(&object, &[6., 2., 31., 3., 2., 32., 0.]), Verdict::Invalid);
    }

    #[test]
    fn compares_canonical_objects_and_zero_without_strings() {
        let schema = [6., 1., 6., 5., 1., 6., 2., 40., 3., -0., 41., 4., 48., 1.];
        assert_eq!(
            validate(&schema, &[6., 2., 41., 4., 48., 1., 40., 3., 0.]),
            Verdict::Valid
        );
        assert_eq!(
            validate(&schema, &[6., 2., 41., 4., 49., 1., 40., 3., 0.]),
            Verdict::Invalid
        );
        assert_eq!(
            validate(&[6., 1., 6., 5., 2., 3., -0., 3., 0.], &[3., 0.]),
            Verdict::Unsupported
        );
    }

    #[test]
    fn rejects_unvisited_unsupported_schema_and_malformed_words() {
        assert_eq!(
            validate(&[6., 1., 2., 6., 1., 31., 6., 1., 32., 1.], &[6., 0.]),
            Verdict::Unsupported
        );
        assert_eq!(validate(&[2.], &[5., 2., 0.]), Verdict::Unsupported);
        assert_eq!(validate(&[2.], &[4., 0., 1.]), Verdict::Unsupported);
    }
}
