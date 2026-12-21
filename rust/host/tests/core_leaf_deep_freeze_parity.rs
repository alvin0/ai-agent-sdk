use ai_agent_sdk::core::leaf::deep_freeze;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Recording {
    input: Value,
    visited: Vec<String>,
}

#[test]
fn traversal_matches_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/primitives/deep-freeze.json"
    ))?;
    for row in rows {
        let mut visited = Vec::new();
        deep_freeze::walk(
            (String::new(), &row.input),
            |(path, value)| {
                let keys = match value {
                    Value::Object(object) => object.keys().cloned().collect(),
                    Value::Array(array) => (0..array.len()).map(|index| index.to_string()).collect(),
                    _ => return Ok::<_, Box<dyn std::error::Error>>(Vec::new()),
                };
                visited.push(path.clone());
                Ok(keys)
            },
            |(path, value), key: String| {
                let child = match value {
                    Value::Array(array) => array.get(key.parse::<usize>()?),
                    _ => value.get(&key),
                };
                Ok((format!("{path}/{key}"), child.ok_or("missing recorded child")?))
            },
        )?;
        assert_eq!(visited, row.visited);
    }
    Ok(())
}
