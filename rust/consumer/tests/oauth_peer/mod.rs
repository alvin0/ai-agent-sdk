//! Isolated HTTP recorder for the SDK's OAuth clients.
use serde_json::{Value, json};
use std::{
    io,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

#[derive(Default, Clone)]
pub struct Trace(Arc<Mutex<Vec<Value>>>);

impl Trace {
    pub fn push(&self, value: Value) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(value);
    }

    pub fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    pub async fn serve(&self, server: TcpListener, replies: Vec<(u16, impl std::fmt::Display)>) -> io::Result<()> {
        for (status, value) in replies {
            let (mut socket, _) = server.accept().await?;
            self.push(read(&mut socket).await?);
            let data = value.to_string();
            let fields = "Content-Type: application/json\r\nConnection: close";
            let response = format!(
                "HTTP/1.1 {status} Fixture\r\n{fields}\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            );
            socket.write_all(response.as_bytes()).await?;
            socket.shutdown().await?;
        }
        Ok(())
    }
}

async fn read(socket: &mut tokio::net::TcpStream) -> io::Result<Value> {
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().map(str::to_owned), parts.next().map(str::to_owned));
    let mut headers = serde_json::Map::new();
    let mut size = 0;
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| io::Error::other("expected header"))?;
        let name = name.to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "content-length" => size = value.parse().map_err(io::Error::other)?,
            "host" | "accept" if value == "*/*" || name == "host" => {}
            _ => {
                headers.insert(name, json!(value));
            }
        }
    }
    let mut body = vec![0; size];
    reader.read_exact(&mut body).await?;
    let body = String::from_utf8(body).map_err(io::Error::other)?;
    Ok(json!({"path":path,"method":method,"headers":headers,"body":body}))
}
