//! Small HTTP/1.1 peer for public SDK integration tests.
use std::io;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

/// Read the small fixed-length POST that the SDK sends to this fixture.
pub async fn request(socket: &mut TcpStream, path: &str) -> io::Result<serde_json::Value> {
    serde_json::from_slice(&raw_request(socket, path).await?).map_err(io::Error::other)
}

/// Keep the bytes so the peer can also check input beyond the fixture parser's tree limit.
pub async fn raw_request(socket: &mut TcpStream, path: &str) -> io::Result<Vec<u8>> {
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    assert_eq!(line.trim_end(), format!("POST {path} HTTP/1.1"));
    let mut length = None;
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = Some(value.trim().parse::<usize>().map_err(io::Error::other)?);
        }
    }
    let size = length.ok_or_else(|| io::Error::other("missing request size"))?;
    let mut body = vec![0; size];
    reader.read_exact(&mut body).await?;
    Ok(body)
}

/// Return one response and close the connection.
pub async fn reply(mut socket: impl tokio::io::AsyncWrite + Unpin, data: &str) -> io::Result<()> {
    let headers = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        data.len()
    );
    socket.write_all(headers.as_bytes()).await?;
    socket.write_all(data.as_bytes()).await?;
    socket.shutdown().await
}
