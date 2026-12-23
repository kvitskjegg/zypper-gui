use std::{io::{BufRead, BufReader, Read, Write}, process::{Child, ChildStdin, ChildStdout, Command, Stdio}, sync::{Mutex, MutexGuard, OnceLock}};
pub const PROTOCOL: &str = "LAB11";
const HELPER: &str = match option_env!("ZYPPER_GUI_HELPER_PATH") { Some(path) => path, None => "/usr/local/libexec/zypper-gui-admin-session" };
struct Session { child: Child, input: ChildStdin, output: BufReader<ChildStdout> }
static SESSION: OnceLock<Mutex<Option<Session>>> = OnceLock::new();
fn state() -> &'static Mutex<Option<Session>> { SESSION.get_or_init(|| Mutex::new(None)) }
pub fn available() -> bool { std::path::Path::new(HELPER).is_file() }
pub fn active() -> bool {
    let Ok(mut slot) = state().try_lock() else { return true; };
    if let Some(s) = slot.as_mut() {
        if matches!(s.child.try_wait(), Ok(None)) { return true; }
    }
    *slot = None; false
}
pub fn unlock() -> Result<(), String> {
    let mut slot = state().lock().map_err(|_| "Session unavailable")?;
    if let Some(s) = slot.as_mut() { if matches!(s.child.try_wait(), Ok(None)) { return Ok(()); } }
    *slot = None;
    let mut child = Command::new("/usr/bin/pkexec").arg(HELPER).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let input = child.stdin.take().ok_or("Missing session input")?;
    let mut output = BufReader::new(child.stdout.take().ok_or("Missing session output")?);
    let mut line = String::new();
    let greeting = output.read_line(&mut line).map_err(|e| e.to_string()).and_then(|_| check_greeting(&line));
    if let Err(e) = greeting { drop(input); let _ = child.wait(); return Err(e); }
    *slot = Some(Session { child, input, output }); Ok(())
}
pub fn lock() {
    if let Ok(mut slot) = state().lock() {
        if let Some(mut s) = slot.take() { let _ = s.input.write_all(b"QUIT\n"); drop(s.input); let _ = s.child.wait(); }
    }
}
pub fn request(parts: &[String]) -> Option<Result<(i32, Vec<u8>, Vec<u8>), String>> {
    let mut slot = state().lock().ok()?;
    let s = slot.as_mut()?;
    if !matches!(s.child.try_wait(), Ok(None)) { *slot = None; return None; }
    let line = parts.iter().map(|p| p.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("")).collect::<Vec<_>>().join(" ");
    let result = (|| -> Result<_, String> {
        writeln!(s.input, "{line}").and_then(|_| s.input.flush()).map_err(|e| e.to_string())?;
        let mut header = String::new(); s.output.read_line(&mut header).map_err(|e| e.to_string())?;
        let fields: Vec<_> = header.split_whitespace().collect();
        if fields.len() != 3 { return Err("Administrator session ended; retry the operation".into()); }
        let rc = fields[0].parse::<i32>().map_err(|_| "Invalid session result")?;
        let a = fields[1].parse::<usize>().map_err(|_| "Invalid session result")?;
        let b = fields[2].parse::<usize>().map_err(|_| "Invalid session result")?;
        if a > 64*1024*1024 || b > 64*1024*1024 { return Err("Session output too large".into()); }
        let (mut out, mut err) = (vec![0; a], vec![0; b]);
        s.output.read_exact(&mut out).and_then(|_| s.output.read_exact(&mut err)).map_err(|e| e.to_string())?;
        Ok((rc, out, err))
    })();
    if result.is_err() { if let Some(s) = slot.take() { drop(s.input); drop(s.output); } }
    Some(result)
}

// Reserve the session mutex for the entire lab. Only a complete framed END
// permits returning the authenticated session to normal request mode.
pub fn take_lab(verb: &str, target: &str) -> Result<(LabReservation, Child, ChildStdin, BufReader<ChildStdout>), String> {
    if !crate::package_variant::MODES.contains(&verb.strip_prefix("live-").unwrap_or(verb)) && !matches!(verb, "dup" | "up" | "update" | "verify" | "install" | "remove" | "reinstall" | "rpm" | "live-install" | "live-remove" | "live-reinstall" | "live-verify" | "live-rpm" | "live-dup" | "live-up") { return Err("Unsupported lab command".into()); }
    let mut slot = state().lock().map_err(|_| "Administrator session unavailable")?;
    let mut s = slot.take().ok_or("Unlock administrator before starting a live test.")?;
    if !matches!(s.child.try_wait(), Ok(None)) { return Err("Administrator session expired. Unlock again.".into()); }
    let live = verb.starts_with("live-");
    let verb = verb.strip_prefix("live-").unwrap_or(verb);
    let prefix = if live { "7472616e73616374696f6e" } else { "6c6162" };
    let encoded = verb.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("");
    let result = (|| -> Result<(), String> {
        let target_hex = target.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("");
        let request = if target.is_empty() { format!("{prefix} {encoded}") } else { format!("{prefix} {encoded} {target_hex}") };
        writeln!(s.input, "{request}").and_then(|_| s.input.flush()).map_err(|e| e.to_string())?;
        let mut header = String::new();
        s.output.read_line(&mut header).map_err(|e| e.to_string())?;
        if let Some(message) = header.strip_prefix("ERROR ") { return Err(message.trim().to_owned()); }
        if header.trim() != PROTOCOL { return Err("Interactive helper protocol mismatch. Reinstall the matching administrator helper and unlock again.".into()); }
        Ok(())
    })();
    if let Err(e) = result { drop(s.input); drop(s.output); let _ = s.child.wait(); return Err(e); }
    Ok((LabReservation(slot), s.child, s.input, s.output))
}

// This guard is acquired and released in the lab worker, not the UI thread.
pub struct LabReservation(MutexGuard<'static, Option<Session>>);
impl LabReservation {
    pub fn restore(mut self, child: Child, input: ChildStdin, output: BufReader<ChildStdout>) {
        *self.0 = Some(Session { child, input, output });
    }
}

fn check_greeting(line: &str) -> Result<(), String> {
    let fields: Vec<_> = line.split_whitespace().collect();
    if fields.is_empty() { return Err("Administrator session was not opened (authentication cancelled or helper failed).".into()); }
    if fields.as_slice() == ["READY", PROTOCOL, env!("CARGO_PKG_VERSION")] { return Ok(()); }
    let actual = if fields.first() == Some(&"READY") { fields.get(1).copied().unwrap_or("legacy/unversioned") } else { "unknown" };
    let version = if fields.first() == Some(&"READY") { fields.get(2).copied().unwrap_or("unknown") } else { "unknown" };
    Err(format!("Administrator helper mismatch: expected {} ({}), received {} ({}). Run install-admin-helper.sh from this release.", PROTOCOL, env!("CARGO_PKG_VERSION"), actual, version))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn matching_greeting() { assert!(check_greeting(&format!("READY {} {}\n", PROTOCOL, env!("CARGO_PKG_VERSION"))).is_ok()); }
    #[test] fn incompatible_greetings() { for line in ["READY\n", "READY LAB6 2.0.0-alpha.20\n", "READY LAB10 wrong\n", "READY LAB9 2.0.0-rc.1\n", "READY LAB10 2.0.0-rc.1\n", "READY LAB10 2.0.0-rc.2\n", "READY LAB10 2.0.0-beta.3\n", "", "garbage\n"] { assert!(check_greeting(line).is_err()); } }
}
