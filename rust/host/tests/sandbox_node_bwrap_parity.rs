#![cfg(all(feature = "companion-sandbox", unix))]

use ai_agent_sdk::{
    TokioHost,
    core::{
        io::AbortController,
        sandbox::node::{
            bwrap,
            profile::{Profile, network_enforcement},
        },
    },
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Recording {
    policy: Value,
    options: Value,
    aliases: Vec<String>,
    variant: String,
    expected: Vec<String>,
    probe: Vec<String>,
    network: String,
}

struct Workspace(PathBuf);

impl Workspace {
    fn prepare() -> Result<Self, Box<dyn Error>> {
        let path = std::env::temp_dir().join(format!("sdk-bwrap-parity-{}", std::process::id()));
        fs::create_dir(&path)?;
        let workspace = Self(path);
        fs::create_dir_all(workspace.0.join("masked/nested"))?;
        fs::write(workspace.0.join("masked/nested/file"), [])?;
        fs::write(workspace.0.join("alias"), [])?;
        Ok(workspace)
    }

    fn root(&self) -> Result<PathBuf, std::io::Error> {
        self.0.canonicalize()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn bwrap_profiles_match_typescript_over_tokio_host() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/sandbox-node/bwrap-profile.json"
    ))?;
    let workspace = Workspace::prepare()?;
    let root = workspace.root()?;
    let host = TokioHost::new()?;
    for case in cases {
        replay(&host, &root, case).await?;
    }
    Ok(())
}

async fn replay(host: &TokioHost, root: &Path, case: Recording) -> Result<(), Box<dyn Error>> {
    let root = root.to_str().ok_or("fixture path is not Unicode")?;
    let place = |path: &str| path.replace("/fixture", root);
    let network = case
        .policy
        .get("network")
        .and_then(Value::as_str)
        .ok_or("missing network mode")?;
    let profile = Profile::plan(
        serde_json::from_str(&place(&case.policy.to_string()))?,
        serde_json::from_str(&place(&case.options.to_string()))?,
        case.aliases.iter().map(|alias| place(alias)).collect(),
        &mut str::cmp,
    )?;
    let actual = bwrap::profile(host, &AbortController::new().signal(), profile, &case.variant).await?;
    assert_eq!(actual, case.expected.iter().map(|arg| place(arg)).collect::<Vec<_>>());
    assert_eq!(bwrap::probe("/fixture", &case.variant), case.probe);
    assert_eq!(network_enforcement(network), case.network);
    Ok(())
}
