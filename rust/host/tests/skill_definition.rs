use ai_agent_sdk::core::{
    io::bridge::{PolicyResult, policy_fault},
    skill,
};
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_typescript_skill_definition_admission() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/skill/definition.json"))?;
    let rows = field(&fixture, "rows").as_array().ok_or("rows")?;
    let outcomes = field(&fixture, "outcomes").as_array().ok_or("outcomes")?;
    for (row, outcome) in rows.iter().zip(outcomes) {
        let input = row.get(1).ok_or("input")?;
        let result = match row.get(0).and_then(Value::as_str) {
            Some("define") => definition(input),
            Some("provider") => skill::dispatch("providerDefinition", &Value::Null, &mut |effect, value| {
                facts(input, effect, &value)
            }),
            _ => skill::dispatch("candidateDefinition", &json!("fixture"), &mut |effect, value| {
                facts(input, effect, &value)
            }),
        };
        assert_eq!(result.err().as_ref(), outcome.get("error"), "{row}");
    }
    Ok(())
}

fn definition(input: &Value) -> PolicyResult {
    skill::dispatch("definition", &Value::Null, &mut |effect, value| {
        facts(input, effect, &value)
    })?;
    for (path, resource) in field(input, "resources").as_object().into_iter().flatten() {
        let context = json!({"path":path,"id":field(input,"id")});
        skill::dispatch("definitionResource", &context, &mut |_, _| {
            Ok(json!(resource.as_str().map(|text| text.encode_utf16().count())))
        })?;
    }
    for row in field(input, "resourceManifest").as_array().into_iter().flatten() {
        skill::dispatch("definitionResourceSummary", field(input, "id"), &mut |effect, value| {
            facts(row, effect, &value)
        })?;
    }
    Ok(Value::Null)
}

fn facts(input: &Value, effect: &str, value: &Value) -> PolicyResult {
    let key = value.as_str().unwrap_or_default();
    let id = field(input, "id");
    let path = field(input, "path");
    Ok(match effect {
        "identity" | "candidateIdentity" => id.clone(),
        "kind" => field(input, "kind").clone(),
        "text" => text(input.get(key)),
        "method" if key == "list" => json!("function"),
        "method" if input.get(key).is_none() => json!("undefined"),
        "method" => json!("string"),
        "object" => json!(input.is_object()),
        "optionalInvocation" => json!(
            field(input, "invocation")
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| json!([format!("invocation.{key}"), value.is_boolean()]))
                .collect::<Vec<_>>()
        ),
        "present" => json!(input.get(key).is_some()),
        "candidateText" => json!([
            text(value.get(0).and_then(Value::as_str).and_then(|key| input.get(key))),
            id
        ]),
        "candidateProvider" => field(input, "provider").clone(),
        "candidateInvocation" => {
            let invocation = field(input, "invocation");
            json!(field(invocation, "modelInvocable").is_boolean() && field(invocation, "userInvocable").is_boolean())
        }
        "reject" => {
            return Err(json!({"name":"SkillCandidateValidationError","reason":value.get(0),"message":value.get(1)}));
        }
        "summaryPath" => json!({"path":path,"length":path.as_str().map(str::len)}),
        "summarySize" => json!({"present":input.get(key).is_some(),"value":input.get(key),"path":path}),
        _ => return Err(policy_fault("Error", format!("Unknown effect {effect}"))),
    })
}

fn text(value: Option<&Value>) -> Value {
    let string = value.and_then(Value::as_str);
    let non_empty = string.is_some_and(|text| {
        !text
            .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
            .is_empty()
    });
    json!({
        "present":value.is_some(),
        "nonEmpty":non_empty,
        "length":string.map(|text| text.encode_utf16().count()),
    })
}

fn field<'a>(value: &'a Value, field: &str) -> &'a Value {
    value.get(field).unwrap_or(&Value::Null)
}

#[test]
fn replays_typescript_skill_manifest_and_defaults() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/skill/definition-glue.json"
    ))?;
    for row in rows {
        let input = field(&row, "input");
        let output = field(&row, "definition");
        let summary = field(&row, "summary");
        definition(input).map_err(|error| error.to_string())?;

        let names = ["id", "description", "whenToUse", "resourceBase"];
        for key in names {
            assert_eq!(input.get(key), output.get(key));
            assert_eq!(output.get(key), summary.get(key));
        }
        assert_eq!(output.get("name"), input.get("name").or_else(|| input.get("id")));
        assert_eq!(summary.get("name"), output.get("name"));
        for (key, default) in skill::DEFAULT_ORIGINS {
            assert_eq!(field(output, key), input.get(key).unwrap_or(&json!(default)));
            assert_eq!(summary.get(key), output.get(key));
        }
        for (key, default) in skill::DEFAULT_INVOCATION {
            let flag = field(input, "invocation").get(key).and_then(Value::as_bool);
            assert_eq!(field(field(output, "invocation"), key), &json!(flag.unwrap_or(default)));
        }
        assert_eq!(summary.get("invocation"), output.get("invocation"));
        assert_eq!(manifest(input)?, field(output, "resourceManifest").clone());
    }
    Ok(())
}

fn manifest(input: &Value) -> Result<Value, Box<dyn Error>> {
    let embedded: Vec<_> = field(input, "resources")
        .as_object()
        .into_iter()
        .flatten()
        .map(|(path, text)| json!({"path":path,"sizeChars":text.as_str().map(|t| t.encode_utf16().count())}))
        .collect();
    let declared = field(input, "resourceManifest")
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let paths: Vec<_> = embedded.iter().map(|entry| field(entry, "path")).collect();
    let mut next = declared.iter();
    let select = |row: &Value| -> Option<&Value> {
        let index = usize::try_from(row.get(1)?.as_u64()?).ok()?;
        if row.get(0)?.as_bool()? {
            embedded.get(index)
        } else {
            declared.get(index)
        }
    };
    let order = skill::dispatch("manifest", &json!(paths), &mut |effect, payload| match effect {
        "nextDeclared" => Ok(next.next().map_or(Value::Null, |row| field(row, "path").clone())),
        "sort" => {
            let rows = payload
                .as_array()
                .ok_or_else(|| policy_fault("Error", "Expected manifest rows"))?;
            let mut order: Vec<_> = rows.iter().enumerate().collect();
            order.sort_by_key(|(_, row)| select(row).and_then(|row| field(row, "path").as_str()));
            Ok(json!(order.into_iter().map(|(index, _)| index).collect::<Vec<_>>()))
        }
        _ => Err(policy_fault("Error", format!("Unexpected effect {effect}"))),
    })
    .map_err(|error| error.to_string())?;
    let rows: Vec<_> = order
        .as_array()
        .ok_or("manifest order")?
        .iter()
        .filter_map(select)
        .collect();
    Ok(json!(rows))
}
