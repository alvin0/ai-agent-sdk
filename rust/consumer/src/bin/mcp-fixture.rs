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
    if let Some(mode) = std::env::args().nth(1).filter(|m| m != "--stall") {
        if let Some(n) = mode.strip_prefix("depth-") {
            let count = n.parse::<usize>().map_err(io::Error::other)?;
            let mut line = String::new();
            io::stdin().read_line(&mut line)?;
            let message: Value = serde_json::from_str(&line)?;
            let id = message.get("id").ok_or_else(|| io::Error::other("no id"))?;
            let nested = format!("{}0{}", "[".repeat(count), "]".repeat(count));
            writeln!(
                io::stdout(),
                r#"{{"jsonrpc":"2.0","id":{id},"result":{{"nested":{nested}}}}}"#
            )?;
            return Ok(());
        }
        return interleave(&mode);
    }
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

fn interleave(mode: &str) -> io::Result<()> {
    let mut replies = Vec::new();
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let message: Value = serde_json::from_str(&line?)?;
        let id = message.get("id");
        let method = message.get("method").and_then(Value::as_str);
        if method.is_none() {
            replies.push(message);
            continue;
        }
        let result = match method {
            Some("initialize") => json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}},
                "serverInfo":{"name":"peer","version":"1"}}),
            Some("notifications/initialized") => continue,
            Some("notifications/cancelled") => {
                replies.push(message);
                let late = json!({"jsonrpc":"2.0","id":3,"result":{"content":[]}});
                writeln!(output, "{late}")?;
                continue;
            }
            Some("tools/list") => {
                if id == Some(&json!(1)) {
                    interrupt(&mut output, mode)?;
                }
                json!({"tools":[{"name":"echo","description":"Answer","inputSchema":{"type":"object"}}]})
            }
            _ if mode == "cancel" && id == Some(&json!(3)) => continue,
            _ => json!({"content":[{"type":"text","text":"🍎"}],"structuredContent":{"id":id,"replies":replies}}),
        };
        let response = json!({"jsonrpc":"2.0","id":id,"result":result});
        writeln!(output, "{response}")?;
        output.flush()?;
    }
    Ok(())
}

fn interrupt(output: &mut impl Write, mode: &str) -> io::Result<()> {
    let frames = match mode {
        "ping" => vec![
            json!({"jsonrpc":"2.0","method":"ping","id":"p"}),
            json!({"jsonrpc":"2.0","method":"fixture/unknown","id":11}),
        ],
        "stray" => vec![json!({"jsonrpc":"2.0","result":{},"id":999})],
        _ => Vec::new(),
    };
    for frame in frames {
        writeln!(output, "{frame}")?;
    }
    Ok(())
}
