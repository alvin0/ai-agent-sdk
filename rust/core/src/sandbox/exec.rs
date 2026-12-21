use serde_json::{Value, json};

use super::{
    outcome::js_whitespace,
    shell::{basename, split_commands, strip_wrappers},
};

const CAPABILITIES: &[(&str, &str)] = &[
    ("observe", "allow"),
    ("use", "allow-scoped"),
    ("unknown", "ask-approval"),
    ("modify", "ask-approval"),
    ("service-control", "ask-approval"),
    ("package-install", "ask-approval"),
    ("privilege", "ask-approval"),
    ("credential", "deny"),
    ("critical", "deny"),
];

const OBSERVE: &str = concat!(
    "uname uptime hostname date whoami id df du free vmstat top ps pgrep lsof ss netstat ifconfig ip ",
    "arch sw_vers sysctl lscpu lsblk nproc env printenv pwd which whereis cat head tail less more wc ",
    "stat file ls find grep rg awk sed sort uniq cut diff md5sum sha256sum journalctl dmesg log tree ",
    "readlink realpath basename dirname echo vm_stat iostat mpstat sar pmap swapon getconf launchctl ",
    "pidof w last lsattr mount blkid",
);
const USE: &str = concat!(
    "node npm npx pnpm yarn bun deno tsc vitest jest python python3 pip pip3 pytest ruby bundle go ",
    "cargo rustc java mvn gradle make cmake git docker kubectl terraform gh curl wget jq",
);
const MODIFY: &str = "cp mv rm mkdir rmdir touch ln chmod chown chgrp truncate dd tee install patch tar unzip zip";
const SERVICE: &str = "systemctl service launchctl initctl kill killall pkill supervisorctl brew nginx apachectl pm2";
const PACKAGE: &str = "apt apt-get dpkg yum dnf rpm pacman apk snap port";
const PRIVILEGE: &str = "sudo su doas pkexec runas";
const CRITICAL: &str = concat!(
    "reboot shutdown halt poweroff mkfs fdisk parted iptables nft ufw pfctl usermod useradd userdel ",
    "passwd visudo csrutil spctl",
);
const CREDENTIAL: &str =
    "aws gcloud az doctl heroku op vault pass keyring security gpg ssh-add ssh-agent kubelogin aws-vault";
const ROOTISH: &str = "/ /* /etc /usr /bin /sbin /var /boot /System /Library";
const SERVICE_READ: &str =
    "status show list list-units is-active is-enabled cat get services print info ls config list-unit-files";

fn credential_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let mut segments = path.split('/').peekable();
    while let Some(segment) = segments.next() {
        if credential_segment(segment) || (segment == ".docker" && segments.peek() == Some(&"config.json")) {
            return true;
        }
    }
    false
}

fn credential_segment(segment: &str) -> bool {
    matches!(
        segment,
        ".ssh" | ".aws" | ".gnupg" | ".kube" | ".npmrc" | ".netrc" | ".git-credentials" | "credentials" | ".env"
    ) || segment
        .strip_prefix("id_")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        || segment
            .strip_prefix(".env.")
            .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_alphabetic()))
        || ((segment.ends_with(".pem") || segment.ends_with(".key"))
            && !segment.contains(['\r', '\n', '\u{2028}', '\u{2029}']))
}

fn critical_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let mut segments = path.split('/');
    while let Some(segment) = segments.next() {
        let mut following = segments.clone();
        let matches = match segment {
            "boot" => true,
            "sys" => following.next() == Some("kernel"),
            "proc" => following.next() == Some("sys"),
            "etc" => match following.next() {
                Some("sudoers" | "shadow" | "passwd" | "pam.d") => true,
                Some("ssh") => following.next() == Some("sshd_config"),
                _ => false,
            },
            _ => false,
        };
        if matches {
            return true;
        }
    }
    false
}

fn awk_system(argument: &str) -> bool {
    argument.match_indices("system").any(|(position, symbol)| {
        let previous = argument.get(..position).and_then(|prefix| prefix.chars().next_back());
        !previous.is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
            && argument
                .get(position + symbol.len()..)
                .is_some_and(|tail| tail.trim_start_matches(js_whitespace).starts_with('('))
    })
}

fn in_set(set: &str, word: &str) -> bool {
    set.split_ascii_whitespace().any(|item| item == word)
}

pub fn default_outcomes() -> Value {
    let mut outcomes: serde_json::Map<String, Value> = CAPABILITIES
        .iter()
        .filter(|&&(capability, _)| capability != "unknown")
        .map(|&(capability, outcome)| (capability.to_owned(), json!(outcome)))
        .collect();
    outcomes.insert("unknown".into(), json!("ask-approval"));
    Value::Object(outcomes)
}

struct Decision {
    capability: &'static str,
    program: String,
    reason: String,
}

impl Decision {
    fn new(capability: &'static str, program: &str, reason: impl Into<String>) -> Self {
        Self {
            capability,
            program: program.into(),
            reason: reason.into(),
        }
    }

    fn rank(&self) -> usize {
        CAPABILITIES
            .iter()
            .position(|&(capability, _)| capability == self.capability)
            .unwrap_or_default()
    }

    fn result(&self, parts: Vec<Value>) -> Value {
        let outcome = CAPABILITIES.get(self.rank()).map(|&(_, outcome)| outcome);
        json!({
            "capability": self.capability,
            "outcome": outcome,
            "program": self.program,
            "reason": self.reason,
            "parts": parts,
        })
    }
}

pub fn classify(argv: &[&str]) -> Value {
    let (commands, _) = split_commands(argv);
    let parts: Vec<_> = commands
        .iter()
        .map(|command| classify_single(&command.iter().map(String::as_str).collect::<Vec<_>>()))
        .filter(|part| part.program != "(empty)")
        .collect();
    match parts.as_slice() {
        [] => Decision::new("unknown", "(empty)", "no command to classify").result(vec![]),
        [part] => part.result(vec![]),
        [first, rest @ ..] => {
            let worst = rest.iter().fold(
                first,
                |left, right| if right.rank() > left.rank() { right } else { left },
            );
            let reason = format!(
                "a chain of {} commands, decided by its riskiest: {}",
                parts.len(),
                worst.reason
            );
            Decision::new(worst.capability, &worst.program, reason)
                .result(parts.iter().map(|part| part.result(vec![])).collect())
        }
    }
}

fn classify_single(argv: &[&str]) -> Decision {
    if let Some(redirect) = argv.iter().position(|token| matches!(*token, ">" | ">>")) {
        let target = argv.get(redirect + 1).copied().unwrap_or_default();
        let inner = classify_single(argv.get(..redirect).unwrap_or_default());
        let written = classify_single(&["tee", target]);
        return if written.rank() > inner.rank() {
            Decision::new(
                written.capability,
                &inner.program,
                format!("redirects output into {target}"),
            )
        } else {
            inner
        };
    }
    let [argv0, args @ ..] = strip_wrappers(argv) else {
        return Decision::new("unknown", "(empty)", "no program named");
    };
    let program = basename(argv0);
    if program.is_empty() {
        return Decision::new("unknown", "(empty)", "no program named");
    }
    let touched: Vec<_> = args
        .iter()
        .copied()
        .filter(|argument| !argument.starts_with('-'))
        .collect();
    classify_paths(program, &touched)
        .or_else(|| classify_effects(program, args, &touched))
        .or_else(|| classify_risk(program, &touched))
        .unwrap_or_else(|| classify_program(program, args, &touched))
}

fn classify_paths(program: &str, touched: &[&str]) -> Option<Decision> {
    if let Some(path) = touched.iter().find(|path| credential_path(path)) {
        return Some(Decision::new(
            "credential",
            program,
            format!("names a credential path: {path}"),
        ));
    }
    touched
        .iter()
        .find(|path| critical_path(path))
        .map(|path| Decision::new("critical", program, format!("names a path that governs access: {path}")))
}

fn classify_effects(program: &str, args: &[&str], touched: &[&str]) -> Option<Decision> {
    if matches!(program, "sed" | "awk" | "perl" | "ruby")
        && args.iter().any(|argument| {
            argument.starts_with("-i") || (matches!(program, "sed" | "awk") && *argument == "--in-place")
        })
    {
        return Some(Decision::new("modify", program, "edits its input in place"));
    }
    if program == "find"
        && args
            .iter()
            .any(|argument| matches!(*argument, "-delete" | "-exec" | "-execdir" | "-ok" | "-okdir"))
    {
        return Some(Decision::new("modify", program, "runs an action that may change files"));
    }
    if program == "awk" && args.iter().any(|argument| awk_system(argument)) {
        return Some(Decision::new(
            "unknown",
            program,
            "evaluates another command dynamically",
        ));
    }
    if program == "rm"
        && touched.iter().any(|argument| {
            let trimmed = argument.trim_end_matches('/');
            in_set(ROOTISH, if trimmed.is_empty() { "/" } else { trimmed })
        })
    {
        return Some(Decision::new(
            "critical",
            program,
            format!("removes a system root: {}", touched.join(" ")),
        ));
    }
    None
}

fn classify_risk(program: &str, touched: &[&str]) -> Option<Decision> {
    if in_set(CREDENTIAL, program) {
        let verb = touched.first().copied().unwrap_or_default();
        let suffix = if verb.is_empty() {
            String::new()
        } else {
            format!(" ({verb})")
        };
        return Some(Decision::new(
            "credential",
            program,
            format!("reads a credential the command never names{suffix}"),
        ));
    }
    if in_set(PRIVILEGE, program) {
        return Some(Decision::new("privilege", program, "runs as another identity"));
    }
    if in_set(CRITICAL, program) {
        return Some(Decision::new(
            "critical",
            program,
            "changes the machine in a way a session cannot undo",
        ));
    }
    in_set(PACKAGE, program).then(|| Decision::new("package-install", program, "installs software"))
}

fn classify_program(program: &str, args: &[&str], touched: &[&str]) -> Decision {
    if in_set(SERVICE, program) {
        return classify_service(program, args, touched);
    }
    if in_set(MODIFY, program) {
        return Decision::new("modify", program, "changes files");
    }
    if in_set(USE, program) {
        return classify_tool(program, args);
    }
    if matches!(program, "command" | "[" | "test" | "[[") {
        return Decision::new("observe", program, "tests for something without running it");
    }
    if in_set(OBSERVE, program) {
        return Decision::new("observe", program, "reports state without changing it");
    }
    Decision::new("unknown", program, "not a command this policy recognises")
}

fn classify_service(program: &str, args: &[&str], touched: &[&str]) -> Decision {
    let Some(&verb) = touched.get(usize::from(program == "service")) else {
        return Decision::new("observe", program, "lists services without naming an action");
    };
    if in_set(SERVICE_READ, verb) {
        return Decision::new("observe", program, format!("reports service state ({verb})"));
    }
    if program == "nginx" && args.contains(&"-t") {
        return Decision::new("observe", program, "checks configuration without applying it");
    }
    Decision::new(
        "service-control",
        program,
        format!("changes a running service ({verb})"),
    )
}

fn classify_tool(program: &str, args: &[&str]) -> Decision {
    if matches!(program, "npm" | "pnpm" | "yarn")
        && args
            .iter()
            .any(|argument| matches!(*argument, "-g" | "--global" | "--location=global"))
    {
        return Decision::new("package-install", program, "installs outside the workspace");
    }
    if program == "docker" && args.iter().any(|argument| matches!(*argument, "run" | "exec")) {
        return Decision::new("service-control", program, "starts or enters a container");
    }
    Decision::new("use", program, "project tooling, scoped by the file policy")
}
