// Conservative presentation only: never use these values to authorize an action.
pub struct Summary { pub upgrades: String, pub new_packages: String, pub removals: String, pub download: String, pub disk: String }
pub fn parse(text: &str) -> Summary {
    let unknown = || "—".to_owned();
    let mut s = Summary { upgrades: unknown(), new_packages: unknown(), removals: unknown(), download: unknown(), disk: unknown() };
    for line in text.lines().map(str::trim) {
        if line == "Nothing to do." { s.upgrades="0".into(); s.new_packages="0".into(); s.removals="0".into(); }
        if let Some(v) = line.strip_prefix("Package download size:") { s.download=v.trim().to_owned(); }
        if line.contains("released by packages that will be removed") {
            // First field of the second row is the signed net disk change.
            if let Some((net, _)) = line.split_once('|') { if !net.trim().is_empty() { s.disk=net.trim().to_owned(); } }
        }
        // Example: 27 packages to upgrade, 1 new, 1 to remove.
        if !line.ends_with('.') || !line.as_bytes().first().map_or(false, |b| b.is_ascii_digit()) { continue; }
        let mut counts = [None; 3];
        let mut recognized = false;
        for part in line.trim_end_matches('.').split(',') {
            let Some((n, rest)) = part.trim().split_once(' ') else { continue; };
            let Ok(n) = n.parse::<u64>() else { continue; };
            let rest=rest.trim();
            let idx=match rest {
                "package to upgrade" | "packages to upgrade" | "to upgrade" => 0,
                "new" | "new package to install" | "new packages to install" => 1,
                "package to remove" | "packages to remove" | "to remove" => 2,
                _ => continue,
            };
            counts[idx]=Some(n); recognized=true;
        }
        if recognized {
            // Only explicitly recognized counts are displayed; omitted categories remain unknown.
            if let Some(n)=counts[0] { s.upgrades=n.to_string(); }
            if let Some(n)=counts[1] { s.new_packages=n.to_string(); }
            if let Some(n)=counts[2] { s.removals=n.to_string(); }
        }
    }
    s
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn observed_summary() {
        let s=parse("27 packages to upgrade, 1 new, 1 to remove.\nPackage download size: 24.0 MiB\n0 B | - 88.6 MiB released by packages that will be removed");
        assert_eq!((s.upgrades.as_str(),s.new_packages.as_str(),s.removals.as_str(),s.download.as_str(),s.disk.as_str()),("27","1","1","24.0 MiB","0 B"));
    }
    #[test] fn unknown_stays_unknown() { assert_eq!(parse("Error").removals,"—"); }
    #[test] fn no_changes() { assert_eq!(parse("Nothing to do.").upgrades,"0"); }
}

// Only read explicit package-list headings. Missing/unrecognized lists are not zero.
pub fn package_lists(text: &str) -> [String; 3] {
    let mut lists: [Vec<String>; 3] = Default::default();
    let mut section = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("The following ") && trimmed.ends_with(':') {
            let lower = trimmed.to_ascii_lowercase();
            section = if lower.contains("to be upgraded") { Some(0) } else if lower.contains("new package") && lower.contains("to be installed") { Some(1) } else if lower.contains("to be removed") { Some(2) } else { None };
        } else if trimmed.is_empty() || !line.starts_with(' ') { section = None; }
        else if let Some(i) = section { lists[i].extend(trimmed.split_whitespace().map(str::to_owned)); }
    }
    let summary = parse(text);
    let counts = [summary.upgrades, summary.new_packages, summary.removals];
    std::array::from_fn(|i| {
        if lists[i].is_empty() { if counts[i] == "0" { "No packages in this category.".into() } else { "Not reported. See technical details for the full Zypper output.".into() } }
        else { lists[i].join("\n") }
    })
}
// The first view shows reported lists together, not an arbitrary empty category.
pub fn review_lists(text: &str) -> [String; 4] {
    let lists = package_lists(text);
    let mut all = Vec::new();
    for (label, list) in ["Updates", "New packages", "Removals"].iter().zip(lists.iter()) {
        if !list.starts_with("Not reported.") && !list.starts_with("No packages in this category.") {
            all.push(format!("{label}:\n{list}"));
        }
    }
    all.push("See technical details for the complete Zypper output, including any other changes.".into());
    [all.join("\n\n"), lists[0].clone(), lists[1].clone(), lists[2].clone()]
}
#[cfg(test)]
mod list_tests {
    use super::*;
    #[test] fn local_rpm_default_review() {
        let text = "The following NEW package is going to be installed:\n  crystal-dock\n\n1 new package to install.";
        let lists = review_lists(text);
        assert!(lists[0].contains("New packages:\ncrystal-dock"));
        assert_eq!(lists[2], "crystal-dock");
        assert!(lists[1].starts_with("Not reported."));
        assert!(review_lists("Error")[0].contains("technical details"));
    }
    #[test] fn explicit_lists() {
        let p = package_lists("The following 2 packages are going to be upgraded:\n  A B\n\nThe following NEW package is going to be installed:\n  C\n\n2 packages to upgrade, 1 new.\n");
        assert_eq!(p[0], "A\nB"); assert_eq!(p[1], "C");
    }
}
