//! Capture request headers and bodies at an isolated loopback server.
use std::{collections::BTreeMap, io};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

/// One fixed-length request.
pub struct Request {
    pub path: String,
    pub headers: BTreeMap<String, String>,
    pub body: serde_json::Value,
}

/// Read a JSON request without relying on header casing or order.
pub async fn request(socket: &mut TcpStream) -> io::Result<Request> {
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let path = line
        .trim_end()
        .strip_prefix("POST ")
        .and_then(|s| s.strip_suffix(" HTTP/1.1"))
        .ok_or_else(|| io::Error::other("expected POST"))?
        .to_owned();
    let mut headers = BTreeMap::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let size = headers
        .get("content-length")
        .ok_or_else(|| io::Error::other("missing request size"))?
        .parse::<usize>()
        .map_err(io::Error::other)?;
    let mut body = vec![0; size];
    reader.read_exact(&mut body).await?;
    Ok(Request {
        path,
        headers,
        body: serde_json::from_slice(&body).map_err(io::Error::other)?,
    })
}

/// Emit an SSE success or a JSON failure.
pub async fn reply(mut socket: TcpStream, status: u16, data: &str) -> io::Result<()> {
    let mime = if status == 200 {
        "text/event-stream"
    } else {
        "application/json"
    };
    let headers = format!(
        "HTTP/1.1 {status} Fixture\r\nContent-Type: {mime}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        data.len()
    );
    socket.write_all(headers.as_bytes()).await?;
    socket.write_all(data.as_bytes()).await?;
    socket.shutdown().await
}
