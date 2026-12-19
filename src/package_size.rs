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

#[derive(Debug, PartialEq, Eq)]
struct Info {
    sizes: (Option<String>, Option<String>),
    summary: String,
    description: String,
}

fn parse_info(output: &str, key: &Key) -> Option<Info> {
    // Only unindented information headings start a new record. A description
    // may itself mention other packages or contain colon-separated text.
    let lines: Vec<_> = output.lines().collect();
    let mut starts: Vec<_> = lines.iter().enumerate()
        .filter_map(|(i, l)| l.starts_with("Information for package ").then_some(i))
        .collect();
    starts.push(lines.len());
    let mut matches = Vec::new();
    for pair in starts.windows(2) {
        let block = &lines[pair[0]+1..pair[1]];
        let mut fields = std::collections::HashMap::new();
        let mut description = Vec::new();
        for (i, line) in block.iter().enumerate() {
            if let Some((label, value)) = line.split_once(':') {
                let label = label.trim();
                if label == "Description" {
                    if !value.trim().is_empty() { description.push(value.trim()); }
                    // Zypper indents the free-text description. Stop at the
                    // next unindented field; never interpret description lines
                    // as identity or size metadata.
                    for line in &block[i+1..] {
                        if !line.is_empty() && !line.starts_with(' ') && !line.starts_with('\t') { break; }
                        description.push(line.trim());
                    }
                    break;
                }
                fields.insert(label, value.trim());
            }
        }
        if ["Name", "Version", "Arch", "Repository"].iter().zip(key)
            .all(|(label, expected)| fields.get(label).copied() == Some(expected.as_str()))
        {
            matches.push(Info {
                sizes: (fields.get("Installed Size").and_then(|v| field_size(v)),
                        fields.get("Download Size").and_then(|v| field_size(v))),
                summary: fields.get("Summary").copied().unwrap_or("").to_owned(),
                description: description.join("\n").trim().to_owned(),
            });
        }
    }
    if matches.len() == 1 { matches.pop() } else { None }
}

pub struct PackageDetails {
    pub sizes: String,
    pub summary: String,
    pub description: String,
}
impl PackageDetails {
    fn unavailable() -> Self {
        Self { sizes: UNAVAILABLE.into(), summary: "No package description available.".into(), description: String::new() }
    }
    fn from_info(info: Info) -> Self {
        // Keep text plain and bounded even for unusually large repository metadata.
        fn bounded(s: &str, limit: usize) -> String {
            let mut chars = s.chars();
            let mut text: String = chars.by_ref().take(limit).collect();
            if chars.next().is_some() { text.push('…'); }
            text
        }
        let summary = if !info.summary.is_empty() {
            info.summary.clone()
        } else {
            info.description.lines().find(|l| !l.trim().is_empty()).unwrap_or("").to_owned()
        };
        let details = if !info.description.is_empty() {
            if !info.summary.is_empty() && info.summary != info.description {
                format!("{}\n\n{}", info.summary, info.description)
            } else { info.description }
        } else if summary.chars().count() > 100 { summary.clone() } else { String::new() };
        Self {
            sizes: display_sizes(info.sizes),
            summary: if summary.is_empty() { "No package description available.".into() } else { bounded(&summary, 512) },
            description: bounded(&details, 16_384),
        }
    }
}

fn zypper() -> Command {
    let mut cmd = Command::new("/usr/bin/zypper");
    cmd.env("LC_ALL", "C").args(["--non-interactive", "--no-refresh"]);
    cmd
}

const UNAVAILABLE: &str = "Package size: Unknown";

fn display_sizes(sizes: (Option<String>, Option<String>)) -> String {
    let mut parts = Vec::new();
    if let Some(installed) = sizes.0 { parts.push(format!("Installed size: {installed}")); }
    if let Some(download) = sizes.1 { parts.push(format!("Download size: {download}")); }
    if parts.is_empty() { UNAVAILABLE.into() } else { parts.join("  ·  ") }
}

pub fn lookup(key: &Key) -> PackageDetails {
    let unavailable = PackageDetails::unavailable;
    if key.iter().any(|s| s.is_empty()) { return unavailable(); }
    // Search results use repository display names. Resolve a unique name (or
    // alias) to the alias, not an arbitrary repository with the same name.
    let mut cmd = zypper();
    cmd.args(["info", "--type", "package"]);
    let mut expected = key.clone();
    if !crate::package_variant::system_repo(&key[3]) {
        let Ok(out) = zypper().args(["repos", "--details"]).output() else { return unavailable(); };
        if !out.status.success() { return unavailable(); }
        let repo_text = String::from_utf8_lossy(&out.stdout);
        let repos: Vec<_> = repo_text.lines().filter_map(|line| {
            let f: Vec<_> = line.split('|').map(str::trim).collect();
            if f.len() < 10 || f[0].parse::<u32>().is_err() { return None; }
            if f[1] == key[3] || f[2] == key[3] { Some((f[1], f[2])) } else { None }
        }).collect();
        if repos.len() != 1 { return unavailable(); }
        cmd.args(["--repo", repos[0].0]);
        expected[3] = repos[0].1.to_owned();
    }
    // Zypper info takes a package name, not install's name.arch=edition
    // selector. It may choose a different version/arch; parse_info rejects it.
    let Ok(out) = cmd.arg("--").arg(&key[0]).output() else { return unavailable(); };
    if !out.status.success() { return unavailable(); }
    let output = String::from_utf8_lossy(&out.stdout);
    match parse_info(&output, &expected) {
        Some(info) => PackageDetails::from_info(info),
        None => unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key() -> Key { ["plocate", "1.1.25-1.2", "x86_64", "repo-oss"].map(str::to_owned) }
    const INFO: &str = "Information for package plocate:\n---\nRepository : repo-oss\nName : plocate\nVersion : 1.1.25-1.2\nArch : x86_64\nInstalled Size : 557.4 KiB\nDescription :\n    Download Size : 1 B\n";
    #[test] fn exact_metadata() {
        assert_eq!(parse_info(INFO, &key()).unwrap().sizes, (Some("557.4 KiB".into()), None));
    }
    #[test] fn observed_games_metadata() {
        let output = "Loading repository data...\nReading installed packages...\n\nInformation for package 0ad:\n----------------------------\nRepository     : Games\nName           : 0ad\nVersion        : 0.28.0-101.92\nArch           : x86_64\nVendor         : obs://build.opensuse.org/games\nInstalled Size : 10.2 MiB\nInstalled      : No\nDescription    :\n    Download Size : 1 B\n";
        let x64 = ["0ad", "0.28.0-101.92", "x86_64", "Games"].map(str::to_owned);
        let i586 = ["0ad", "0.28.0-101.90", "i586", "Games"].map(str::to_owned);
        assert_eq!(display_sizes(parse_info(output, &x64).unwrap().sizes), "Installed size: 10.2 MiB");
        assert_eq!(parse_info(output, &i586), None);
        assert_eq!(display_sizes(parse_info(INFO, &key()).unwrap().sizes), "Installed size: 557.4 KiB");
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
        assert_eq!(parse_info(&both, &key()).unwrap().sizes, (Some("557.4 KiB".into()), Some("128 KiB".into())));
        assert_eq!(parse_info(&format!("{INFO}{INFO}"), &key()), None);
        assert_eq!(field_size("unknown"), None);
    }
    #[test] fn summary_and_description() {
        let text = INFO.replace("Description :\n    Download Size : 1 B",
            "Summary : A fast file locator\nDescription :\n    Find files by name.\n\n    Information for package example is also available.\n    Download Size : 1 B\nDistribution : openSUSE");
        let info = parse_info(&text, &key()).unwrap();
        assert_eq!(info.sizes, (Some("557.4 KiB".into()), None));
        assert_eq!(info.summary, "A fast file locator");
        assert_eq!(info.description, "Find files by name.\n\nInformation for package example is also available.\nDownload Size : 1 B");
        let details = PackageDetails::from_info(info);
        assert_eq!(details.summary, "A fast file locator");
        assert!(details.description.starts_with("A fast file locator\n\nFind files"));
        assert!(!details.description.contains("Distribution"));
    }
    #[test] fn description_fallback_and_missing() {
        let text = INFO.replace("    Download Size : 1 B", "    Fast file search.\n    Uses an index.");
        let details = PackageDetails::from_info(parse_info(&text, &key()).unwrap());
        assert_eq!(details.summary, "Fast file search.");
        assert_eq!(details.description, "Fast file search.\nUses an index.");
        let empty = INFO.replace("    Download Size : 1 B", "");
        assert_eq!(PackageDetails::from_info(parse_info(&empty, &key()).unwrap()).summary,
                   "No package description available.");
    }

}
