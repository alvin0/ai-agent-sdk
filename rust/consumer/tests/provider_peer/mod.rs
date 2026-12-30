//! Loopback HTTP requests and responses.
pub mod read;
pub use read::request;
use std::io;
use tokio::{io::AsyncWriteExt, net::TcpStream};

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
