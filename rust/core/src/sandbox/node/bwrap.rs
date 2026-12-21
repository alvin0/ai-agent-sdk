use super::profile::{Profile, ProfileFs};
use crate::{
    io::{AbortSignal, Host, HostError},
    sandbox::{grants, path},
};

pub const PROGRAM: &str = "bwrap";
pub use super::facade_defaults::BWRAP_STATUS_FD as STATUS_FD;
pub const DENIAL_SIGNATURES: &[&str] = &[
    "read-only file system",
    "permission denied",
    "operation not permitted",
    "resource busy or locked",
    "device or resource busy",
];

pub fn base_args(variant: &str, network: &str) -> Vec<String> {
    let mut args = Vec::new();
    if network != "allow-all" {
        args.push("--unshare-net".into());
    }
    args.extend(["--ro-bind", "/", "/", "--dev", "/dev"].map(String::from));
    if variant == "full" {
        args.extend(["--proc", "/proc"].map(String::from));
    }
    args.extend(
        [
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-user",
            "--new-session",
            "--die-with-parent",
            "--cap-drop",
            "ALL",
            "--json-status-fd",
        ]
        .map(String::from),
    );
    args.push(STATUS_FD.to_string());
    args
}

pub fn probe(workspace_root: &str, variant: &str) -> Vec<String> {
    let mut args = base_args(variant, "allow-all");
    args.extend(["--chdir", workspace_root, "--", "true"].map(String::from));
    args
}

pub async fn profile(
    host: &impl Host,
    signal: &AbortSignal,
    input: Profile,
    variant: &str,
) -> Result<Vec<String>, HostError> {
    let fs = ProfileFs::new(host, signal);
    let mut mounts = Mounts {
        args: base_args(variant, &input.network),
        seal: Vec::new(),
    };
    let layers = fs.resolve_layers(input.layers).await?;
    for (index, layer) in layers.iter().enumerate() {
        let previously_writable = || grants::access(&layer.path, layers.iter().take(index), &input.baseline) == "write";
        bind(&fs, layer, previously_writable, &mut mounts).await?;
    }
    for alias in input.aliases {
        let real = fs.realpath(&alias).await?;
        if grants::access(&alias, layers.iter(), &input.baseline) == "write" {
            mounts.args.extend(["--ro-bind-try".into(), real.clone(), real]);
        }
    }
    mounts.finish(fs.realpath(&input.workspace_root).await?);
    Ok(mounts.args)
}

struct Mounts {
    args: Vec<String>,
    seal: Vec<String>,
}

impl Mounts {
    fn mask_directory(&mut self, path: &str) {
        self.args.extend(["--tmpfs".into(), path.into()]);
        self.seal.push(path.into());
    }

    fn finish(&mut self, workspace_root: String) {
        // Seal children before parents, after all narrower grants have mounted.
        self.seal
            .sort_by_cached_key(|path| std::cmp::Reverse(path::depth(path)));
        for path in self.seal.drain(..) {
            self.args.extend(["--remount-ro".into(), path]);
        }
        self.args.extend(["--chdir".into(), workspace_root]);
    }
}

async fn bind(
    fs: &ProfileFs<'_, impl Host>,
    layer: &grants::Entry,
    previously_writable: impl FnOnce() -> bool,
    mounts: &mut Mounts,
) -> Result<(), HostError> {
    let real = &layer.path;
    if layer.access == "write" {
        mounts.args.extend(["--bind".into(), real.clone(), real.clone()]);
    } else if !fs.test("exists", real).await? {
        // Reserve absent protected names when a broader writable layer can create them.
        if previously_writable() {
            mounts.mask_directory(real);
        }
    } else {
        let mask = mask_point(fs, real).await?;
        if layer.access == "read" && mask == *real {
            mounts.args.extend(["--ro-bind-try".into(), real.clone(), real.clone()]);
        } else if fs.test("isDirectory", &mask).await? {
            mounts.mask_directory(&mask);
        } else {
            mounts.args.extend(["--ro-bind-try".into(), "/dev/null".into(), mask]);
        }
    }
    Ok(())
}

async fn mask_point(fs: &ProfileFs<'_, impl Host>, path: &str) -> Result<String, HostError> {
    let mut candidate = path::normalize(path);
    loop {
        let parent = path::normalize(&fs.text("dirname", &candidate).await?);
        if parent == candidate {
            return Err(HostError::Other(format!(
                "bubblewrap cannot mask {path}: no ancestor of it can carry a mount point, \
                 so this policy has no profile that expresses it"
            )));
        }
        if fs.test("isReadableDirectory", &parent).await? {
            return Ok(candidate);
        }
        candidate = parent;
    }
}
