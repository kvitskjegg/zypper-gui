use std::{path::{Path, PathBuf}, process::Command};

pub struct Inspection {
    pub path: String, pub name: String, pub version: String, pub arch: String,
    pub size: String, pub signature: String, pub compat: String, pub sha256: String,
    pub installed: String, pub requires: String, pub signature_details: String,
}
fn rpm(args: &[&str], path: &Path) -> Result<std::process::Output, String> {
    Command::new("/usr/bin/rpm").env("LC_ALL", "C").args(args).arg("--").arg(path).output().map_err(|e| e.to_string())
}
fn checked(out: std::process::Output) -> Result<String, String> {
    if !out.status.success() { return Err(format!("RPM: {}", String::from_utf8_lossy(&out.stderr))); }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
// Use the KDE file dialog, without a shell or elevated privileges.
pub fn choose() -> Result<Option<PathBuf>, String> {
    let out = Command::new("/usr/bin/kdialog").args(["--title", "Choose local RPM", "--getopenfilename", "", "*.rpm|RPM packages"]).output().map_err(|e| format!("Cannot open kdialog: {e}"))?;
    if out.status.code() == Some(1) { return Ok(None); }
    if !out.status.success() { return Err(format!("File dialog: {}", out.status)); }
    let value = String::from_utf8(out.stdout).map_err(|e| e.to_string())?;
    let path = PathBuf::from(value.trim_end_matches(['\n', '\r']));
    Ok(if path.as_os_str().is_empty() { None } else { Some(path) })
}
fn sha256(path: &Path) -> Result<String,String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() { return Err("Choose a regular RPM file".into()); }
    let output = Command::new("/usr/bin/sha256sum").stdin(std::process::Stdio::from(file)).output().map_err(|e| e.to_string())?;
    let text = checked(output)?;
    let digest = text.split_whitespace().next().unwrap_or("");
    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) { return Err("Invalid SHA-256 result".into()); }
    Ok(digest.to_ascii_lowercase())
}
fn signature_status(text: &str, success: bool) -> &'static str {
    let upper = text.to_ascii_uppercase();
    if upper.contains("NOTTRUSTED") { "Signing key not trusted" }
    else if upper.contains("NOKEY") { "Signing key missing" }
    else if !success || upper.contains("NOT OK") || upper.contains("BAD SIGNATURE") { "Verification failed" }
    else if upper.lines().any(|l| l.contains("SIGNATURE") && l.trim_end().ends_with(": OK")) { "Signature check passed" }
    else { "No verified signature" }
}
pub fn inspect(path: &Path) -> Result<Inspection, String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() { return Err("Choose a regular RPM file".into()); }
    let digest = sha256(&path)?;
    let metadata = checked(rpm(&["-qp", "--queryformat", "%{NAME}\n%{VERSION}-%{RELEASE}\n%{ARCH}\n"], &path)?)?;
    let fields: Vec<_> = metadata.lines().collect();
    if fields.len() != 3 || fields.iter().any(|v| v.is_empty()) { return Err("Unexpected RPM metadata".into()); }
    let (name, version, arch) = (fields[0], fields[1], fields[2]);
    let (signature, signature_details) = match rpm(&["-Kv"], &path) {
        Ok(out) => {
            let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            (signature_status(&text, out.status.success()).to_owned(), format!("RPM signature check ({}):\n{text}", out.status))
        }, Err(e) => ("Check unavailable".into(), e)
    };
    let host = std::env::consts::ARCH;
    let compat = if arch == "noarch" || arch == host { "Matches system" } else { "Different architecture — review required" };
    let installed = match Command::new("/usr/bin/rpm").env("LC_ALL", "C").args(["-q", "--queryformat", "%{VERSION}-%{RELEASE}.%{ARCH}\n", "--", name]).output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).lines().collect::<Vec<_>>().join(", "),
        Ok(out) if out.status.code() == Some(1) && String::from_utf8_lossy(&out.stdout).contains("is not installed") => "Not installed".into(),
        _ => "Could not determine installed version".into(),
    };
    let requires = checked(rpm(&["-qpR"], &path)?).unwrap_or_else(|e| format!("Cannot read requirements: {e}"));
    if sha256(&path)? != digest { return Err("RPM changed during inspection. Choose it again.".into()); }
    Ok(Inspection { sha256: digest, path: path.to_string_lossy().into_owned(), name: name.into(), version: version.into(), arch: arch.into(), size: if meta.len() >= 1073741824 { format!("{:.1} GiB", meta.len() as f64 / 1073741824.0) } else if meta.len() >= 1048576 { format!("{:.1} MiB", meta.len() as f64 / 1048576.0) } else { format!("{:.1} KiB", meta.len() as f64 / 1024.0) }, signature, compat: compat.into(), installed, requires, signature_details })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn signature_status_is_conservative() {
        assert_eq!(signature_status("Header signature: NOKEY", false), "Signing key missing");
        assert_eq!(signature_status("Header signature: NOTTRUSTED", false), "Signing key not trusted");
        assert_eq!(signature_status("Header signature: OK", true), "Signature check passed");
        assert_eq!(signature_status("Header signature: OK", false), "Verification failed");
        assert_eq!(signature_status("Header signature: OK\nPayload digest: NOT OK", true), "Verification failed");
        assert_eq!(signature_status("SHA256 digest: OK", true), "No verified signature");
    }
}
