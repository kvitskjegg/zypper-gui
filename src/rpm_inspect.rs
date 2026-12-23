use std::{io::Read, path::{Path, PathBuf}, process::{Command, Stdio}};

pub struct Inspection {
    pub path: String, pub name: String, pub version: String, pub arch: String,
    pub size: String, pub signature: String, pub compat: String, pub sha256: String,
    pub installed: String, pub requires: String, pub signature_details: String, pub integrity: String, pub key_ids: Vec<String>, pub install_policy: i32,
}
fn rpm(args: &[&str], path: &Path) -> Result<std::process::Output, String> {
    Command::new("/usr/bin/rpm").env("LC_ALL", "C").args(args).arg("--").arg(path).output().map_err(|e| e.to_string())
}
fn checked(out: std::process::Output) -> Result<String, String> {
    if !out.status.success() { return Err(format!("RPM: {}", String::from_utf8_lossy(&out.stderr))); }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
// Prefer the localized Downloads folder, falling back to Home.
fn dialog_start_dir() -> PathBuf {
    let downloads = Command::new("/usr/bin/xdg-user-dir").arg("DOWNLOAD").output().ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|p| PathBuf::from(p.trim_end_matches(['\n', '\r'])))
        .filter(|p| p.is_absolute() && p.is_dir());
    downloads.or_else(|| std::env::var_os("HOME").map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())).unwrap_or_default()
}
// Use the KDE file dialog, without a shell or elevated privileges.
fn choose_file(title: &str, filter: &str) -> Result<Option<PathBuf>, String> {
    let out = Command::new("/usr/bin/kdialog").args(["--title", title, "--getopenfilename"])
        .arg(dialog_start_dir()).arg(filter).output().map_err(|e| format!("Cannot open kdialog: {e}"))?;
    if out.status.code() == Some(1) { return Ok(None); }
    if !out.status.success() { return Err(format!("File dialog: {}", out.status)); }
    let value = String::from_utf8(out.stdout).map_err(|e| e.to_string())?;
    let path = PathBuf::from(value.trim_end_matches(['\n', '\r']));
    Ok(if path.as_os_str().is_empty() { None } else { Some(path) })
}
pub fn choose() -> Result<Option<PathBuf>, String> {
    choose_file("Choose local RPM", "*.rpm|RPM packages")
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
fn missing_key_ids(text: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if !lower.contains("signature") || !lower.contains("nokey") { continue; }
        if let Some((_, tail)) = lower.split_once("key id ") {
            let id: String = tail.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if matches!(id.len(), 8 | 16 | 40 | 64) && !ids.contains(&id) { ids.push(id); }
        }
    }
    ids
}
fn integrity_status(text: &str) -> &'static str {
    let upper = text.to_ascii_uppercase();
    if upper.contains("NOT OK") || upper.contains("BAD SIGNATURE") || upper.lines().any(|l| l.trim_end().ends_with(": BAD")) { "Verification failed" }
    else if upper.lines().any(|l| l.contains("PAYLOAD SHA256 DIGEST") && l.trim_end().ends_with(": OK"))
        && upper.lines().any(|l| l.contains("HEADER SHA256 DIGEST") && l.trim_end().ends_with(": OK")) { "Reported SHA-256 checks passed" }
    else { "See signature details" }
}
fn signature_status(text: &str, success: bool) -> &'static str {
    let upper = text.to_ascii_uppercase();
    if upper.contains("NOT OK") || upper.contains("BAD SIGNATURE") || upper.lines().any(|l| l.trim_end().ends_with(": BAD")) { "Verification failed" }
    else if upper.contains("NOTTRUSTED") { "Signing key not trusted" }
    else if upper.contains("NOKEY") { "Signing key missing" }
    else if !success { "Verification failed" }
    else if upper.lines().any(|l| l.contains("SIGNATURE") && l.trim_end().ends_with(": OK")) { "Signature check passed" }
    else { "No verified signature" }
}
// 0: blocked/unknown result, 1: verified, 2: publisher not verified.
// The privileged helper independently rechecks the private copy.
fn install_policy(text: &str, rc: Option<i32>, path: &Path) -> i32 {
    let mut header = false; let mut payload = false;
    let mut signed = false; let mut missing = false;
    let heading = format!("{}:", path.display());
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line == heading { continue; }
        let upper = line.to_ascii_uppercase();
        match upper.as_str() {
            "HEADER SHA256 DIGEST: OK" => { header = true; continue; },
            "PAYLOAD SHA256 DIGEST: OK" => { payload = true; continue; },
            "HEADER SHA1 DIGEST: OK" | "HEADER SHA512 DIGEST: OK" |
            "PAYLOAD SHA512 DIGEST: OK" | "PAYLOAD SHA256 ALT DIGEST: OK" |
            "PAYLOAD SHA512 ALT DIGEST: OK" | "MD5 DIGEST: OK" => continue,
            _ => (),
        }
        let Some((identity, result)) = upper.rsplit_once(": ") else { return 0; };
        let Some((kind, id)) = identity.split_once(" SIGNATURE, KEY ID ") else { return 0; };
        let kind = kind.strip_prefix("HEADER ").unwrap_or(kind);
        let Some((version, algorithm)) = kind.split_once(' ') else { return 0; };
        if !version.strip_prefix('V').is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
            || algorithm.is_empty() || !algorithm.bytes().all(|b| b.is_ascii_alphanumeric() || b"_/-".contains(&b))
            || !(8..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_hexdigit()) { return 0; }
        signed = true;
        match result { "OK" => (), "NOKEY" => missing = true, _ => return 0 }
    }
    if !header || !payload { return 0; }
    if missing && rc == Some(1) { 2 }
    else if !missing && rc == Some(0) { if signed { 1 } else { 2 } }
    else { 0 }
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
    let (signature, signature_details, integrity, key_ids, install_policy) = match rpm(&["-Kv"], &path) {
        Ok(out) => {
            let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            (signature_status(&text, out.status.success()).to_owned(), format!("SHA-256 of selected file: {digest}\nRPM signature check ({}):\n{text}", out.status), integrity_status(&text).to_owned(), missing_key_ids(&text), install_policy(&text, out.status.code(), &path))
        }, Err(e) => ("Check unavailable".into(), e, "Not checked".into(), Vec::new(), 0)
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
    Ok(Inspection { sha256: digest, path: path.to_string_lossy().into_owned(), name: name.into(), version: version.into(), arch: arch.into(), size: if meta.len() >= 1073741824 { format!("{:.1} GiB", meta.len() as f64 / 1073741824.0) } else if meta.len() >= 1048576 { format!("{:.1} MiB", meta.len() as f64 / 1048576.0) } else { format!("{:.1} KiB", meta.len() as f64 / 1024.0) }, signature, compat: compat.into(), installed, requires, signature_details, integrity, key_ids, install_policy })
}

const MAX_KEY_BYTES: usize = 24 * 1024;
pub struct KeyCandidate {
    pub armor: String,
    pub fingerprint: String,
    pub fingerprints: Vec<String>,
    pub identity: String,
    pub source: String,
}
pub fn choose_key_file() -> Result<Option<PathBuf>, String> {
    choose_file("Choose publisher public key", "*.asc *.key *.gpg|Public key files")
}
pub fn inspect_key(path: &Path) -> Result<KeyCandidate, String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    if !path.is_file() { return Err("Choose a regular public key file.".into()); }
    let mut armor = String::new();
    std::fs::File::open(&path).map_err(|e| e.to_string())?.take((MAX_KEY_BYTES + 1) as u64).read_to_string(&mut armor).map_err(|e| e.to_string())?;
    if armor.len() <= MAX_KEY_BYTES
        && armor.matches("-----BEGIN ").count() == 1
        && armor.matches("-----END ").count() == 1
    {
        if let Some(start) = armor.find("-----BEGIN PGP PUBLIC KEY BLOCK-----") {
            if let Some(end) = armor.find("-----END PGP PUBLIC KEY BLOCK-----") {
                if end > start {
                    armor = armor[start..end + "-----END PGP PUBLIC KEY BLOCK-----".len()].to_owned();
                }
            }
        }
    }
    if !valid_armor(&armor) { return Err("Choose one ASCII-armored OpenPGP public key (maximum 24 KiB). Private keys and key bundles are not accepted.".into()); }
    let mut child = Command::new("/usr/bin/gpg").args(["--no-options", "--batch", "--no-tty", "--no-autostart", "--no-default-keyring", "--with-colons", "--with-fingerprint", "--with-subkey-fingerprint", "--show-keys"])
        .env("LC_ALL", "C").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Cannot inspect GPG key (install gpg2): {e}"))?;
    use std::io::Write;
    child.stdin.take().ok_or("Missing GPG input")?.write_all(armor.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err("GPG could not read the public key.".into()); }
    let (fingerprints, identity) = parse_key(&String::from_utf8_lossy(&out.stdout))?;
    Ok(KeyCandidate { armor, fingerprint: fingerprints[0].clone(), fingerprints, identity, source: path.to_string_lossy().into_owned() })
}
fn valid_armor(s: &str) -> bool {
    let t = s.trim();
    !s.is_empty() && s.len() <= MAX_KEY_BYTES && s.is_ascii() &&
        t.starts_with("-----BEGIN PGP PUBLIC KEY BLOCK-----") && t.ends_with("-----END PGP PUBLIC KEY BLOCK-----") &&
        t.matches("-----BEGIN ").count() == 1 && t.matches("-----END ").count() == 1
}
fn parse_key(text: &str) -> Result<(Vec<String>, String), String> {
    let mut fingerprints = Vec::new();
    let mut identities = Vec::new();
    let mut primary = 0;
    let mut accept_fingerprint = false;
    for line in text.lines() {
        let f: Vec<_> = line.split(':').collect();
        match f.first().copied().unwrap_or("") {
            "sec" | "ssb" => return Err("Private keys are not accepted".into()),
            "pub" | "sub" => {
                let primary_key = f[0] == "pub";
                if primary_key { primary += 1; }
                let invalid = matches!(f.get(1).copied(), Some("r" | "e" | "d" | "i"));
                if primary_key && invalid { return Err("Public key is revoked, expired or invalid".into()); }
                accept_fingerprint = !invalid;
            }
            "fpr" if accept_fingerprint => {
                let v = f.get(9).copied().unwrap_or("");
                if !matches!(v.len(), 40 | 64) || !v.bytes().all(|c| c.is_ascii_hexdigit()) { return Err("Invalid key fingerprint".into()); }
                fingerprints.push(v.to_ascii_uppercase()); accept_fingerprint = false;
            }
            "uid" => { if let Some(uid) = f.get(9) { identities.push(uid.to_string()); } }
            _ => {}
        }
    }
    if primary != 1 || fingerprints.is_empty() { return Err("Exactly one public key is required".into()); }
    Ok((fingerprints, if identities.is_empty() { "No publisher identity provided".into() } else { identities.join("\n") }))
}
impl KeyCandidate {
    pub fn matches_missing(&self, ids: &[String]) -> bool {
        self.fingerprints.iter().any(|f| ids.iter().any(|id| f.to_ascii_lowercase().ends_with(id)))
    }
}
pub fn recheck(path: &Path, expected: &str) -> Result<Inspection, String> {
    let r = inspect(path)?;
    if r.sha256 != expected { return Err("RPM changed since inspection. Choose the file again.".into()); }
    Ok(r)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn key_ids_and_integrity() {
        let text = "Header V4 EdDSA/SHA512 Signature, key ID bb6794d1: NOKEY\nHeader SHA256 digest: OK\nPayload SHA256 digest: OK";
        assert_eq!(missing_key_ids(text), vec!["bb6794d1".to_string()]);
        assert_eq!(integrity_status(text), "Reported SHA-256 checks passed");
        assert_eq!(signature_status(&format!("{text}\nPayload digest: NOT OK"), false), "Verification failed");
    }
    #[test] fn key_listing_is_conservative() {
        let listing = "pub:-:4096:1:12345678:0:0::::scSC:\nfpr:::::::::0C93DB12AED47A34C129979D87572EC9285BE872:\nuid:::::::::Example publisher:";
        let (f, uid) = parse_key(listing).unwrap();
        assert_eq!(f[0], "0C93DB12AED47A34C129979D87572EC9285BE872");
        assert_eq!(uid, "Example publisher");
        assert!(parse_key(&format!("{listing}\n{listing}")).is_err());
        assert!(parse_key(&listing.replace("pub:-", "pub:e")).is_err());
        assert!(!valid_armor("-----BEGIN PGP PRIVATE KEY BLOCK-----"));
        let candidate = KeyCandidate { armor: String::new(), fingerprint: f[0].clone(), fingerprints: f, identity: uid, source: String::new() };
        assert!(candidate.matches_missing(&["285be872".into()]));
        assert!(!candidate.matches_missing(&["bb6794d1".into()]));

    }
    #[test] fn local_install_policy_is_conservative() {
        let digest = "Header SHA256 digest: OK\nPayload SHA256 digest: OK";
        let sig = "Header V4 EdDSA/SHA512 Signature, key ID bb6794d1: ";
        let path = Path::new("/tmp/package.rpm");
        assert_eq!(install_policy(digest, Some(0), path), 2);
        assert_eq!(install_policy(&format!("{sig}NOKEY\n{digest}"), Some(1), path), 2);
        assert_eq!(install_policy(&format!("{sig}OK\n{digest}"), Some(0), path), 1);
        assert_eq!(install_policy(&format!("{sig}NOKEY\n{digest}\nPayload digest: NOT OK"), Some(1), path), 0);
        assert_eq!(install_policy(&format!("{sig}NOTTRUSTED\n{digest}"), Some(1), path), 0);
        assert_eq!(install_policy(&format!("{sig}OK"), Some(0), path), 0);
    }
    #[test] fn signature_status_is_conservative() {
        assert_eq!(signature_status("Header signature: NOKEY", false), "Signing key missing");
        assert_eq!(signature_status("Header signature: NOTTRUSTED", false), "Signing key not trusted");
        assert_eq!(signature_status("Header signature: OK", true), "Signature check passed");
        assert_eq!(signature_status("Header signature: OK", false), "Verification failed");
        assert_eq!(signature_status("Header signature: OK\nPayload digest: NOT OK", true), "Verification failed");
        assert_eq!(signature_status("SHA256 digest: OK", true), "No verified signature");
    }
}
