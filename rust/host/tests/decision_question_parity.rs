use ai_agent_sdk_core::decision::QuestionKind;
use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Deserialize)]
struct Fixture {
    kind: String,
    args: Vec<Value>,
    value: Value,
}

#[test]
fn replays_decision_question_constructors() -> Result<(), Box<dyn std::error::Error>> {
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/decision/question-constructors.json"
    ))?;
    for Fixture { kind, args, value } in fixtures {
        let kind = QuestionKind::parse(&kind).ok_or("invalid fixture question kind")?;
        let mut args = args.into_iter();
        let instructions = args.next().ok_or("missing fixture instructions")?;
        let detail = args.next();
        let supplied = detail.is_some();
        let fields = kind.fields(
            |label| Value::String(label.to_owned()),
            [instructions, detail.unwrap_or_default()],
            supplied,
        );
        let actual = fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect::<Map<_, _>>();
        assert_eq!(Value::Object(actual), value);
    }
    Ok(())
}
