//! Offline MCP child for the stdio consumer test. Echo the exact RPC trace.
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

fn reply(method: &str, trace: &[Value]) -> io::Result<Value> {
    let mut result = match method {
        "server/discover" => json!({"supportedVersions":["2026-07-28"],"capabilities":{"tools":{"listChanged":false}}}),
        "tools/list" => json!({"tools":[{"name":"add","description":"Add numbers","inputSchema":{"type":"object"}}]}),
        "tools/call" => json!({
            "content":[{"type":"text","text":"42"}],
            "structuredContent":{"trace":trace,"marker":std::env::var("MCP_FIXTURE").ok()}
        }),
        _ => return Err(io::Error::other("unexpected fixture request")),
    };
    let fields = result
        .as_object_mut()
        .ok_or_else(|| io::Error::other("fixture result"))?;
    fields.insert("resultType".into(), json!("complete"));
    fields.insert("ttlMs".into(), json!(0));
    fields.insert("cacheScope".into(), json!("private"));
    fields.insert(
        "_meta".into(),
        json!({"io.modelcontextprotocol/serverInfo":{"name":"calculator","version":"1.0"}}),
    );
    Ok(result)
}

fn main() -> io::Result<()> {
    let mut trace = Vec::new();
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let message: Value = serde_json::from_str(&line?)?;
        trace.push(message.clone());
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("missing method"))?;
        if std::env::args().nth(1).as_deref() == Some("--stall") {
            std::thread::sleep(std::time::Duration::from_secs(30));
            return Ok(());
        }
        let result = reply(method, &trace)?;
        let response = json!({"jsonrpc":"2.0","id":message.get("id"),"result":result});
        write!(output, "{response}\r\n")?;
        output.flush()?;
    }
    Ok(())
}
