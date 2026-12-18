// Read-only metadata for the exact selected package. Never treat a dependency
// transaction's download total as this package's size.
use std::process::Command;
type Key = [String; 4]; // name, edition, arch, repository (display name)

fn field_size(value: &str) -> Option<String> {
    let fields: Vec<_> = value.split_whitespace().collect();
    if fields.len() == 2 && matches!(fields[1], "B" | "KiB" | "MiB" | "GiB" | "TiB")
        && fields[0].parse::<f64>().is_ok_and(|n| n.is_finite() && n >= 0.0)
    { Some(value.to_owned()) } else { None }
}

fn parse_info(output: &str, key: &Key) -> Option<(Option<String>, Option<String>)> {
    // Stop at the free-text Description field. Don't accept metadata from the
    // description, or combine fields from multiple information records.
    let mut matches = Vec::new();
    for block in output.split("Information for package ").skip(1) {
        let mut fields = std::collections::HashMap::new();
        for line in block.lines().skip(1) {
            if let Some((label, value)) = line.split_once(':') {
                let label = label.trim();
                if label == "Description" { break; }
                fields.insert(label, value.trim());
            }
        }
        if ["Name", "Version", "Arch", "Repository"].iter().zip(key)
            .all(|(label, expected)| fields.get(label).copied() == Some(expected.as_str()))
        {
            matches.push((fields.get("Installed Size").and_then(|v| field_size(v)),
                          fields.get("Download Size").and_then(|v| field_size(v))));
        }
    }
    if matches.len() == 1 { matches.pop() } else { None }
}

fn zypper() -> Command {
    let mut cmd = Command::new("/usr/bin/zypper");
    cmd.env("LC_ALL", "C").args(["--non-interactive", "--no-refresh"]);
    cmd
}

const UNAVAILABLE: &str = "Size not available for selected package variant";

fn display_sizes(sizes: (Option<String>, Option<String>)) -> String {
    let mut parts = Vec::new();
    if let Some(installed) = sizes.0 { parts.push(format!("Installed size: {installed}")); }
    if let Some(download) = sizes.1 { parts.push(format!("Download size: {download}")); }
    if parts.is_empty() { UNAVAILABLE.into() } else { parts.join("  ·  ") }
}

pub fn lookup(key: &Key) -> String {
    let unavailable = UNAVAILABLE;
    if key.iter().any(|s| s.is_empty()) { return unavailable.into(); }
    // Search results use repository display names. Resolve a unique name (or
    // alias) to the alias, not an arbitrary repository with the same name.
    let mut cmd = zypper();
    cmd.args(["info", "--type", "package"]);
    let mut expected = key.clone();
    if key[3] != "@System" && key[3] != "System Packages" {
        let Ok(out) = zypper().args(["repos", "--details"]).output() else { return unavailable.into(); };
        if !out.status.success() { return unavailable.into(); }
        let repo_text = String::from_utf8_lossy(&out.stdout);
        let repos: Vec<_> = repo_text.lines().filter_map(|line| {
            let f: Vec<_> = line.split('|').map(str::trim).collect();
            if f.len() < 10 || f[0].parse::<u32>().is_err() { return None; }
            if f[1] == key[3] || f[2] == key[3] { Some((f[1], f[2])) } else { None }
        }).collect();
        if repos.len() != 1 { return unavailable.into(); }
        cmd.args(["--repo", repos[0].0]);
        expected[3] = repos[0].1.to_owned();
    }
    // Zypper info takes a package name, not install's name.arch=edition
    // selector. It may choose a different version/arch; parse_info rejects it.
    let Ok(out) = cmd.arg("--").arg(&key[0]).output() else { return unavailable.into(); };
    if !out.status.success() { return unavailable.into(); }
    let output = String::from_utf8_lossy(&out.stdout);
    match parse_info(&output, &expected) {
        Some(sizes) => display_sizes(sizes),
        None => unavailable.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key() -> Key { ["plocate", "1.1.25-1.2", "x86_64", "repo-oss"].map(str::to_owned) }
    const INFO: &str = "Information for package plocate:\n---\nRepository : repo-oss\nName : plocate\nVersion : 1.1.25-1.2\nArch : x86_64\nInstalled Size : 557.4 KiB\nDescription :\n    Download Size : 1 B\n";
    #[test] fn exact_metadata() {
        assert_eq!(parse_info(INFO, &key()), Some((Some("557.4 KiB".into()), None)));
    }
    #[test] fn observed_games_metadata() {
        let output = "Loading repository data...\nReading installed packages...\n\nInformation for package 0ad:\n----------------------------\nRepository     : Games\nName           : 0ad\nVersion        : 0.28.0-101.92\nArch           : x86_64\nVendor         : obs://build.opensuse.org/games\nInstalled Size : 10.2 MiB\nInstalled      : No\nDescription    :\n    Download Size : 1 B\n";
        let x64 = ["0ad", "0.28.0-101.92", "x86_64", "Games"].map(str::to_owned);
        let i586 = ["0ad", "0.28.0-101.90", "i586", "Games"].map(str::to_owned);
        assert_eq!(display_sizes(parse_info(output, &x64).unwrap()), "Installed size: 10.2 MiB");
        assert_eq!(parse_info(output, &i586), None);
        assert_eq!(display_sizes(parse_info(INFO, &key()).unwrap()), "Installed size: 557.4 KiB");
        assert_eq!(display_sizes((None, None)), UNAVAILABLE);
    }
    #[test] fn different_identity_rejected() {
        for (i, value) in [(0, "other"), (1, "1.0"), (2, "i586"), (3, "other-repo")] {
            let mut k = key(); k[i] = value.into();
            assert_eq!(parse_info(INFO, &k), None);
        }
    }
    #[test] fn reported_download_and_duplicates() {
        let both = INFO.replace("Description :", "Download Size : 128 KiB\nDescription :");
        assert_eq!(parse_info(&both, &key()), Some((Some("557.4 KiB".into()), Some("128 KiB".into()))));
        assert_eq!(parse_info(&format!("{INFO}{INFO}"), &key()), None);
        assert_eq!(field_size("unknown"), None);
    }
}
