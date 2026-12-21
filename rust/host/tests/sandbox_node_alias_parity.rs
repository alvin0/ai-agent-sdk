#![cfg(all(feature = "companion-sandbox", unix))]

use ai_agent_sdk::{
    TokioHost,
    core::{
        io::AbortController,
        sandbox::node::aliases::{Limits, scan},
    },
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    error::Error,
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Recording {
    roots: Vec<String>,
    options: Limits,
    expected: Value,
}

struct Directory(PathBuf);

impl Directory {
    fn create() -> Result<Self, std::io::Error> {
        let path = std::env::temp_dir().join(format!("sdk-alias-parity-{}", std::process::id()));
        fs::create_dir(&path)?;
        let directory = Self(path);
        let root = &directory.0;
        fs::create_dir_all(root.join("tree/branch"))?;
        fs::write(root.join("original"), [])?;
        fs::hard_link(root.join("original"), root.join("tree/alias"))?;
        fs::hard_link(root.join("original"), root.join("tree/branch/nested"))?;
        symlink(root.join("tree"), root.join("tree/branch/loop"))?;
        Ok(directory)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn alias_scan_replays_typescript_on_tokio_host() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Recording> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/sandbox-node/aliases.json"))?;
    let directory = Directory::create()?;
    let root = directory.0.canonicalize()?;
    let host = TokioHost::new()?;
    let signal = AbortController::new().signal();
    for row in rows {
        let paths = row
            .roots
            .iter()
            .map(|path| root.join(path).to_string_lossy().into_owned())
            .collect();
        let mut result = scan(&host, &signal, paths, row.options).await?;
        for alias in &mut result.aliased {
            *alias = Path::new(alias).strip_prefix(&root)?.to_string_lossy().into_owned();
        }
        result.aliased.sort();
        assert_eq!(serde_json::to_value(result)?, row.expected);
    }
    Ok(())
}
