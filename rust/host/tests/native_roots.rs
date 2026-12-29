//! Run each trust-store history in a fresh process without changing the parent environment.
use ai_agent_sdk::{TokioHost, core::io::HostError};
use std::{env, fs, io, path::Path, process::Command};

const INVALID: &str = "-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\n";
const VALID: &str = include_str!("../../../tests/fixtures/tls/localhost-cert.pem");
const CHILD: &str = "SDK_TEST_NATIVE_ROOTS";

#[test]
fn native_roots() -> io::Result<()> {
    if let Ok(scenario) = env::var(CHILD) {
        return exercise(&scenario);
    }
    for scenario in ["host", "recover"] {
        isolated(scenario)?;
    }
    #[cfg(feature = "wire-responses")]
    isolated("model")?;
    Ok(())
}

fn isolated(scenario: &str) -> io::Result<()> {
    let path = env::temp_dir().join(format!("sdk-roots-{}-{scenario}.pem", std::process::id()));
    fs::File::create_new(&path)?;
    let result = Command::new(env::current_exe()?)
        .args(["--exact", "native_roots", "--nocapture"])
        .env(CHILD, scenario)
        .env("SSL_CERT_FILE", &path)
        .env("SSL_CERT_DIR", "")
        .status();
    fs::remove_file(path)?;
    assert!(result?.success(), "{scenario}");
    Ok(())
}

#[cfg(feature = "wire-responses")]
fn model() -> Result<ai_agent_sdk::runtime::http::HttpModel, ai_agent_sdk::Error> {
    ai_agent_sdk::runtime::http::HttpModel::new("https://localhost/responses", || async { Ok("fixture".into()) })
}

fn rejects_invalid_roots(path: &Path) -> io::Result<()> {
    fs::write(path, INVALID)?;
    assert!(matches!(TokioHost::new(), Err(HostError::Network(message)) if message == "builder error"));
    #[cfg(feature = "wire-responses")]
    assert_eq!(
        model().err(),
        Some(ai_agent_sdk::Error::host("Unable to initialize the HTTP client"))
    );
    Ok(())
}

fn exercise(scenario: &str) -> io::Result<()> {
    let file = env::var_os("SSL_CERT_FILE").ok_or_else(|| io::Error::other("missing trust store"))?;
    let path = Path::new(&file);
    if scenario == "recover" {
        fs::write(path, INVALID.replace("AQID", "!!!!"))?;
        assert!(TokioHost::new().is_ok());
        rejects_invalid_roots(path)?;
    }
    fs::write(path, format!("{INVALID}{VALID}\n"))?;
    #[cfg(feature = "wire-responses")]
    if scenario == "model" {
        assert!(model().is_ok());
        fs::write(path, INVALID)?;
    }
    assert!(TokioHost::new().is_ok());
    fs::write(path, INVALID)?;
    #[cfg(feature = "wire-responses")]
    assert!(model().is_ok());
    assert!(TokioHost::new().is_ok());
    Ok(())
}

async fn respond(listener: &tokio::net::TcpListener) -> io::Result<tokio::net::TcpStream> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let (mut socket, _) = listener.accept().await?;
    let mut lines = BufReader::new(&mut socket).lines();
    while let Some(line) = lines.next_line().await? {
        if line.is_empty() {
            break;
        }
    }
    socket.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").await?;
    Ok(socket)
}

#[tokio::test]
async fn separate_hosts_have_separate_connection_pools() -> Result<(), Box<dyn std::error::Error>> {
    use ai_agent_sdk::core::io::{AbortController, Host, HttpRequest};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let request = HttpRequest {
        method: "GET".into(),
        url: format!("http://{}/", listener.local_addr()?),
        headers: Vec::new(),
        body: None,
    };
    let signal = AbortController::new().signal();
    let first = TokioHost::new()?;
    let second = TokioHost::new()?;
    let calls = async {
        assert_eq!(first.fetch(request.clone(), &signal).await?.status, 204);
        assert_eq!(second.fetch(request, &signal).await?.status, 204);
        Ok::<_, HostError>(())
    };
    let server = async {
        let keep_alive = respond(&listener).await?;
        let other = respond(&listener).await?;
        assert_ne!(keep_alive.peer_addr()?, other.peer_addr()?);
        Ok::<_, io::Error>(())
    };
    let exchanges = async { tokio::join!(calls, server) };
    let (received, served) = tokio::time::timeout(std::time::Duration::from_secs(5), exchanges).await?;
    received?;
    served?;
    Ok(())
}
