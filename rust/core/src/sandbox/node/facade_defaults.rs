pub const BWRAP_STATUS_FD: u32 = 3;

pub const WINDOWS_UNAVAILABLE_REASON: &str = concat!(
    "process confinement on win32 needs a Win32 restricted-token backend, which is not bundled; ",
    "the in-process fence still applies, so use fence(policy) or run with danger-full-access under explicit approval",
);

pub const ENV_MARKER: &str = "AI_AGENT_SDK_SANDBOX";
pub const BASELINE: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TERM",
    "TZ",
    "PWD",
    "SHELL",
    "TMPDIR",
    "TEMP",
    "TMP",
    "SystemRoot",
    "SystemDrive",
    "windir",
    "COMSPEC",
    "PATHEXT",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "NUMBER_OF_PROCESSORS",
    "OS",
    "PROCESSOR_ARCHITECTURE",
];
pub const MODE_ENV_MARKER: &str = "AI_AGENT_SDK_SANDBOX_MODE";
