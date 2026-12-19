use std::{process::Command, path::PathBuf};

pub fn update_verb(release: &str) -> Option<&'static str> {
    let id = release.lines().find_map(|l| l.strip_prefix("ID=")).unwrap_or("").trim().trim_matches(|c| c == '\"' || c == '\'');
    match id { "opensuse-tumbleweed" | "opensuse-slowroll" => Some("dup"), "opensuse-leap" => Some("up"), _ => None }
}
pub fn system_update_verb() -> Option<&'static str> {
    update_verb(&std::fs::read_to_string("/etc/os-release").ok()?)
}

#[derive(Clone)]
pub struct Changes { pub label: String, pub action: String, pub args: Vec<String>, pub lock_row: Option<String>, pub variant: Option<(String,String)> }
impl Changes {
    pub fn new(kind: &str, target: &str) -> Result<Self,String> {
        if crate::package_variant::MODES.contains(&kind) {
            let args = crate::package_variant::args(kind, target)?;
            let fields: Vec<_> = target.split('|').collect();
            let action = crate::package_variant::label(kind).to_owned();
            let label = format!("{action} {} {} ({}){}", fields[0], fields[1], fields[2],
                if fields[3].is_empty() { String::new() } else { format!(" · {}", fields[3]) });
            return Ok(Self {label, action, args, lock_row: None, variant: Some((kind.into(),target.into()))});
        }
        let (label, action, mut args) = match kind {
            "reinstall" => {
                if target.is_empty() || !target.as_bytes()[0].is_ascii_alphanumeric() && target.as_bytes()[0] != b'_' || target.len() > 255 || !target.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c)) { return Err("Invalid package name".into()); }
                (format!("Reinstall {target}"), "Reinstall", vec!["install".into(), "--force".into(), "--".into(), target.into()])
            }
            "install" | "remove" => {
                if target.is_empty() || target.starts_with('-') || !target.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c)) { return Err("Invalid package name".into()); }
                (format!("{} {target}", if kind == "install" {"Install"} else {"Remove"}), if kind == "install" {"Install"} else {"Remove"}, vec![kind.to_owned(), "--".into(), target.into()])
            }
            "rpm" => {
                let p = PathBuf::from(target).canonicalize().map_err(|e|e.to_string())?;
                if !p.is_file() || p.extension().and_then(|v|v.to_str()) != Some("rpm") { return Err("Choose a local RPM file".into()); }
                ("Install local RPM".into(), "Install", vec!["install".into(), "--".into(), p.to_str().ok_or("Invalid file path")?.into()])
            }
            "update" => {
                let verb = system_update_verb().ok_or("Unsupported distribution: no automatic update command")?;
                (if verb == "dup" { "Distribution upgrade".into() } else { "System update".into() }, "Update system", vec![verb.into()])
            }
            "verify" => ("System check".into(), "Apply fixes", vec!["verify".into()]),
            _ => return Err("Unknown action".into()),
        };
        Ok(Self {label, action: action.into(), args: std::mem::take(&mut args), lock_row: None, variant: None})
    }
    pub fn admin(kind: &str, target: &str, value: &str) -> Result<Self,String> {
        let target = target.trim(); let value = value.trim();
        if target.is_empty() || target.starts_with('-') || target.chars().any(|c| c.is_control() || c.is_whitespace()) { return Err("Enter or select a valid name".into()); }
        if kind.starts_with("repo-") && target.parse::<u32>().is_ok() { return Err("Numeric aliases are not supported by this interface".into()); }
        let (action, args): (&str, Vec<String>) = match kind {
            "repo-add" => {
                if !(value.starts_with("https://") || value.starts_with("http://")) || value.chars().any(|c| c.is_whitespace() || c.is_control()) { return Err("Enter an HTTP or HTTPS repository URL".into()); }
                ("Add repository", vec!["addrepo".into(), "--".into(), value.into(), target.into()])
            }
            "repo-remove" => ("Remove repository", vec!["removerepo".into(), "--".into(), target.into()]),
            "repo-enable" | "repo-disable" => (if kind == "repo-enable" { "Enable repository" } else { "Disable repository" }, vec!["modifyrepo".into(), if kind == "repo-enable" { "--enable".into() } else { "--disable".into() }, "--".into(), target.into()]),
            "repo-priority" => { let n = value.parse::<u32>().map_err(|_| "Enter a positive priority")?; if n == 0 { return Err("Enter a positive priority".into()); } ("Change priority", vec!["modifyrepo".into(), "--priority".into(), n.to_string(), "--".into(), target.into()]) }
            "lock-add" => { if !target.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c)) { return Err("Enter an exact package name".into()); } ("Add lock", vec!["addlock".into(), "--".into(), target.into()]) },
            "lock-remove" => {
                let fields: Vec<_> = value.split('|').map(str::trim).collect();
                if fields.len() < 4 || fields[1] != target { return Err("Select a valid lock first".into()); }
                let n = fields[0].parse::<u32>().map_err(|_| "Invalid lock number")?;
                if n == 0 { return Err("Invalid lock number".into()); }
                ("Remove lock", vec!["removelock".into(), "--".into(), n.to_string()])
            }
            _ => return Err("Unknown action".into()),
        };
        Ok(Self { label: if kind == "lock-remove" { format!("{action}: {target}") } else { format!("{action}: {target} {value}") }, action: action.into(), args, lock_row: if kind == "lock-remove" { Some(value.into()) } else { None }, variant: None })
    }
    pub fn command(&self) -> String {
        let args = self.args.iter().map(|a| format!("'{}'", a.replace('\'', "'\\''"))).collect::<Vec<_>>().join(" ");
        format!("sudo zypper {}{args}", if self.variant.is_some() { "--no-refresh " } else { "" })
    }
    pub fn preview(&self) -> Result<(bool,String),String> {
        let request = if let Some((mode, target)) = &self.variant {
            vec!["preview-variant".into(), mode.clone(), target.clone()]
        } else {
            let mut request = vec!["preview".to_owned()]; request.extend(self.args.clone()); request
        };
        if let Some(result) = crate::admin_session::request(&request) {
            let (code, out, err) = result?;
            return Ok((code == 0, format!("{}\n{}\nProcess result: exit status: {code}", String::from_utf8_lossy(&out), String::from_utf8_lossy(&err))));
        }
        let mut args = self.args.clone(); args.insert(1,"--dry-run".into());
        let out = Command::new("/usr/bin/pkexec").args(["/usr/bin/env", "LC_ALL=C.UTF-8", "/usr/bin/zypper", "--non-interactive"]).args(if self.variant.is_some() { &["--no-refresh"][..] } else { &[][..] }).args(args).output().map_err(|e|e.to_string())?;
        let text = format!("{}\n{}\nProcess result: {}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr),out.status);
        Ok((out.status.success(), text))
    }
    pub fn execute(&self) -> Result<i32,String> {
        if let Some(expected) = &self.lock_row {
            let rows = crate::admin_rows(5, true)?;
            if !rows.iter().any(|r| r[3] == *expected) { return Err("Lock list changed. Cancel and refresh before removing a lock.".into()); }
        }
        if matches!(self.args.first().map(String::as_str), Some("addlock" | "removelock" | "addrepo" | "removerepo" | "modifyrepo")) {
            let mut request = vec!["admin".to_owned()];
            request.extend(self.args.clone());
            if let Some(row) = &self.lock_row { request.push(row.clone()); }
            if let Some(result) = crate::admin_session::request(&request) {
                let (code, out, err) = result?;
                if code != 0 { return Err(format!("Administrative operation returned {code}. Refresh before retrying.\n{}\n{}", String::from_utf8_lossy(&out), String::from_utf8_lossy(&err))); }
                return Ok(code);
            }
        }
        // mktemp creates a private directory. The shell receives only positional arguments.
        let out = Command::new("/usr/bin/mktemp").args(["-d", "/tmp/zypper-gui-slint.XXXXXXXX"]).output().map_err(|e|e.to_string())?;
        if !out.status.success() { return Err("Could not create private status directory".into()); }
        let dir = PathBuf::from(String::from_utf8(out.stdout).map_err(|e|e.to_string())?.trim_end());
        let file = dir.join("status");
        let result = (|| {
            Command::new("/usr/bin/konsole").args(["--nofork", "-e", "/bin/bash", "-c", "status=$1; shift; /usr/bin/pkexec /usr/bin/zypper \"$@\"; rc=$?; printf '%s\\n' \"$rc\" > \"$status\"; exit \"$rc\"", "zypper-gui"]).arg(&file).args(if self.variant.is_some() { &["--no-refresh"][..] } else { &[][..] }).args(&self.args).status().map_err(|e|format!("Cannot open Konsole: {e}"))?;
            std::fs::read_to_string(&file).map_err(|_| "Terminal closed before a result was recorded. Check package history.".to_owned())?.trim().parse::<i32>().map_err(|_|"Invalid exit status".into())
        })();
        let _ = std::fs::remove_dir_all(dir); result
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;
    #[test] fn distribution_commands() {
        for (id, expected) in [("opensuse-tumbleweed",Some("dup")),("opensuse-slowroll",Some("dup")),("opensuse-leap",Some("up")),("fedora",None),("",None)] {
            assert_eq!(update_verb(&format!("ID=\"{id}\"\n")), expected);
        }
    }
}
