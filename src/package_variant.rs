// Exact package identities. No glob, capability, path or arbitrary flags.
use std::cmp::Ordering;
use std::process::Command;

pub const ARCHES: &[&str] = &["noarch", "x86_64", "i586", "i686", "i486", "i386", "aarch64", "armv7hl", "armv6hl", "ppc64le", "ppc64", "s390x", "riscv64"];
pub const MODES: &[&str] = &["variant-install", "variant-upgrade", "variant-downgrade", "variant-reinstall", "variant-remove"];

fn token(s: &str, extra: &[u8]) -> bool {
    !s.is_empty() && s.len() <= 255 && (s.as_bytes()[0].is_ascii_alphanumeric() || s.starts_with('_'))
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}
fn alias(s: &str) -> bool {
    token(s, b"_.+:-@") && !s.bytes().all(|b| b.is_ascii_digit())
}
pub fn system_repo(s: &str) -> bool {
    matches!(s, "@System" | "(System Packages)" | "System Packages")
}
pub fn label(mode: &str) -> &'static str {
    match mode {
        "variant-install" => "Install", "variant-upgrade" => "Upgrade",
        "variant-downgrade" => "Downgrade", "variant-reinstall" => "Reinstall",
        "variant-remove" => "Remove", _ => "",
    }
}

pub fn args(mode: &str, target: &str) -> Result<Vec<String>, String> {
    let f: Vec<_> = target.split('|').collect();
    if !MODES.contains(&mode) || f.len() != 4
        || !token(f[0], b"_.+-") || !token(f[1], b"_.+~-^:")
        || !ARCHES.contains(&f[2]) || (mode == "variant-remove" && !f[3].is_empty())
        || (mode != "variant-remove" && (!alias(f[3]) || system_repo(f[3])))
    { return Err("Unsupported package identity. Refresh and select a package again.".into()); }
    // An explicit full edition must contain a version and release.
    let edition = f[1].split_once(':').map_or(f[1], |(_, v)| v);
    if !edition.split_once('-').is_some_and(|(v,r)| token(v, b"_.+~^") && !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.+~^".contains(&b)))
        || f[1].split_once(':').is_some_and(|(e,v)| e.is_empty() || !e.bytes().all(|b| b.is_ascii_digit()) || v.contains(':'))
    { return Err("Package edition is incomplete.".into()); }
    let mut args: Vec<String> = vec![(if mode == "variant-remove" {"remove"} else {"install"}).into(), "--name".into()];
    if mode != "variant-remove" {
        args.extend(["--from".into(), f[3].into()]);
        if mode == "variant-reinstall" { args.push("--force".into()); }
        if mode == "variant-downgrade" { args.push("--oldpackage".into()); }
    }
    args.extend(["--".into(), format!("{}.{}={}", f[0], f[2], f[1])]);
    Ok(args)
}

pub fn resolve_repo(text: &str, display: &str) -> Option<String> {
    let matches: Vec<_> = text.lines().filter_map(|line| {
        let f: Vec<_> = line.split('|').map(str::trim).collect();
        if f.len() < 10 || f[0].parse::<u32>().is_err() { return None; }
        if f[1] == display || f[2] == display { Some((f[1], f[3])) } else { None }
    }).collect();
    if matches.len() != 1 || matches[0].1 != "Yes" || !alias(matches[0].0) { return None; }
    // Zypper accepts both aliases and names. Refuse even an alias/name collision.
    let selected = matches[0].0;
    let count = text.lines().filter(|line| {
        let f: Vec<_> = line.split('|').map(str::trim).collect();
        f.len() >= 10 && f[0].parse::<u32>().is_ok() && (f[1] == selected || f[2] == selected)
    }).count();
    (count == 1).then(|| selected.to_owned())
}

fn mode_for(row: &[String;5], installed: &[String]) -> &'static str {
    match row[4].as_str() {
        "installed" => "variant-reinstall",
        "not-installed" => "variant-install",
        "other-version" if installed.len() == 1 => match crate::package_sort::evr_cmp(&row[1], &installed[0]) {
            Ordering::Greater => "variant-upgrade",
            Ordering::Less => "variant-downgrade",
            Ordering::Equal => "variant-install",
        },
        "other-version" => "variant-install",
        _ => "",
    }
}

pub struct Actions { pub mode: String, pub target: String, pub remove: String, pub note: String }
pub fn lookup(row: &[String;5]) -> Actions {
    let mut result = Actions { mode: String::new(), target: String::new(), remove: String::new(), note: String::new() };
    if row[4] == "installed" {
        let target = format!("{}|{}|{}|", row[0], row[1], row[2]);
        if args("variant-remove", &target).is_ok() { result.remove = target; }
    }
    if system_repo(&row[3]) {
        result.note = "Installed locally. This version is not in the current repository data.".into();
        return result;
    }
    let Ok(out) = Command::new("/usr/bin/zypper").env("LC_ALL", "C")
        .args(["--non-interactive", "--no-refresh", "repos", "--details"]).output() else {
        result.note = "Repository information unavailable. Refresh repositories.".into(); return result;
    };
    let alias = if out.status.success() { resolve_repo(&String::from_utf8_lossy(&out.stdout), &row[3]) } else { None };
    let Some(alias) = alias else {
        result.note = "Repository unavailable or ambiguous. Refresh repositories.".into(); return result;
    };
    let mut installed = Vec::new();
    if row[4] == "other-version" {
        match crate::search(&row[0], 0) {
            Ok((rows, false)) => {
                installed = rows.into_iter().filter(|r| r[0] == row[0] && r[4] == "installed").map(|r| r[1].clone()).collect();
                installed.sort(); installed.dedup();
            }
            _ => { result.note = "Installed version could not be checked. Refresh repositories.".into(); return result; }
        }
        if installed.is_empty() { result.note = "Installed version could not be checked. Search again.".into(); return result; }
    }
    let mode = mode_for(row, &installed);
    let target = format!("{}|{}|{}|{alias}", row[0], row[1], row[2]);
    if args(mode, &target).is_ok() {
        result.target = target; result.mode = mode.into();
        if row[4] == "other-version" && installed.len() == 1 {
            result.note = format!("Installed version: {}", installed[0]);
        }
    } else { result.note = "This package identity is not supported for direct installation.".into(); }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn exact_args() {
        let s = "snappergui|2.0.0~beta.1-2.1|x86_64|home:bjarte_k";
        assert_eq!(args("variant-upgrade", s).unwrap(), ["install","--name","--from","home:bjarte_k","--","snappergui.x86_64=2.0.0~beta.1-2.1"]);
        assert!(args("variant-downgrade",s).unwrap().contains(&"--oldpackage".into()));
        assert!(args("variant-reinstall",s).unwrap().contains(&"--force".into()));
        assert_eq!(args("variant-remove","foo|1:2-3|i586|").unwrap(), ["remove","--name","--","foo.i586=1:2-3"]);
        for s in ["foo*|1-1|x86_64|repo","foo|1|x86_64|repo","foo|1-1|badarch|repo","foo|1-1|x86_64|https://repo","foo|1-1|x86_64|1","foo|1-1|x86_64|@System","foo|1-1|x86_64|--force"] { assert!(args("variant-install",s).is_err(), "{s}"); }
    }
    #[test] fn classify() {
        let row = ["snappergui","2.0.0~beta.1-2.1","x86_64","Linux Desktop Tools","other-version"].map(str::to_owned);
        assert_eq!(mode_for(&row,&["1.0.0-8.1".into()]),"variant-upgrade");
        assert_eq!(mode_for(&row,&["3.0.0-1".into()]),"variant-downgrade");
    }
    #[test] fn unique_repo() {
        let repo = "1 | home:bjarte_k | Linux Desktop Tools | Yes | Yes | Yes | 99 | 99 | rpm-md | https://example.invalid";
        assert_eq!(resolve_repo(repo,"Linux Desktop Tools").as_deref(),Some("home:bjarte_k"));
        assert!(resolve_repo(&format!("{repo}\n{}",repo.replace("home:bjarte_k","other")),"Linux Desktop Tools").is_none());
        assert!(resolve_repo(&repo.replace(" | Yes |"," | No |"),"Linux Desktop Tools").is_none());
    }
}
