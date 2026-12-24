//! Why the engine refused a reply of the host. The run reports the reason, and
//! the lead of a team can read it.
use crate::run_engine::wire::WireFault;

/// After one of these words the decoder repeats the value that it found.
const FOUND: [&str; 4] = [
    "invalid type: ",
    "invalid value: ",
    "unknown variant ",
    "unknown field ",
];

/// The reason without the refused value, which can be private, and without its
/// place in the packet, which says nothing to the author of the reply.
pub(super) fn reason(fault: &WireFault) -> String {
    let text = fault.to_string();
    let found = FOUND
        .iter()
        .filter_map(|word| text.find(word).map(|at| at + word.len()))
        .min();
    let Some(found) = found else {
        return without_place(&text).to_owned();
    };
    let (head, tail) = text.split_at(found);
    let (value, expected) = tail.rsplit_once(", expected ").unwrap_or((tail, ""));
    let kind = value.split(['"', '`']).next().unwrap_or_default();
    let head = format!("{head}{kind}");
    match without_place(expected) {
        "" => head.trim_end().to_owned(),
        expected => format!("{}, expected {expected}", head.trim_end()),
    }
}

fn without_place(text: &str) -> &str {
    text.rsplit_once(" at line ").map_or(text, |(reason, _)| reason)
}

#[cfg(test)]
mod tests {
    use super::{WireFault, reason};
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    enum Word {
        Known,
        Other,
    }

    fn refused<T: for<'de> Deserialize<'de>>(input: &str) -> Option<String> {
        serde_json::from_str::<T>(input)
            .err()
            .map(|error| reason(&WireFault::Input(error)))
    }

    #[test]
    fn a_reason_never_repeats_the_refused_value() {
        let sequence = "Invalid agent run input: invalid type: string, expected a sequence";
        for input in [
            r#""a private note""#,
            r#""a \"quoted\" note, expected at line 5""#,
            r#""tick ` and at line 7""#,
        ] {
            assert_eq!(refused::<Vec<u32>>(input).as_deref(), Some(sequence));
        }
        assert_eq!(
            refused::<Vec<u32>>("5").as_deref(),
            Some("Invalid agent run input: invalid type: integer, expected a sequence")
        );
        assert_eq!(
            refused::<Vec<u32>>("null").as_deref(),
            Some("Invalid agent run input: invalid type: null, expected a sequence")
        );
        assert_eq!(
            refused::<Word>(r#""private""#).as_deref(),
            Some("Invalid agent run input: unknown variant, expected `known` or `other`")
        );
        assert!(serde_json::from_str::<Word>(r#""known""#).is_ok_and(|word| matches!(word, Word::Known | Word::Other)));
    }

    #[test]
    fn a_reason_without_a_value_stays_as_it_is() {
        assert_eq!(
            refused::<Vec<u32>>("[1,").as_deref(),
            Some("Invalid agent run input: EOF while parsing a value")
        );
    }
}
