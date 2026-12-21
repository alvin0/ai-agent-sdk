//! Facts shared by the portable probe and generated Node facade.

/// Platform chains in preference order.
pub const CHAINS: &[(&str, &[&str])] = &[
    ("linux", &["bwrap", "bwrap-restricted"]),
    ("darwin", &["seatbelt"]),
    ("win32", &[]),
];

/// First release with the bubblewrap setup fix.
pub const MINIMUM_SAFE_VERSION: [u64; 3] = [0, 12, 0];

/// Policy facts about a runner, in descriptor publication order.
pub const RUNNERS: &[Runner] = &[
    Runner {
        id: "bwrap",
        enforcement: "full",
        separator: &["--"],
        restricted: false,
    },
    Runner {
        id: "bwrap-restricted",
        enforcement: "partial",
        separator: &["--"],
        restricted: true,
    },
    Runner {
        id: "seatbelt",
        enforcement: "full",
        separator: &[],
        restricted: false,
    },
];

/// Static properties of a confinement runner.
pub struct Runner {
    pub id: &'static str,
    pub enforcement: &'static str,
    pub separator: &'static [&'static str],
    pub restricted: bool,
}
