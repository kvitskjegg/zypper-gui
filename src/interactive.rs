//! Experimental authenticated previews and opt-in single-package transactions.
use std::{io::{BufRead, Read, Write}, sync::mpsc::{self, Receiver, Sender, RecvTimeoutError}, time::{Duration, Instant}};

#[derive(Clone, Debug)]
pub struct Prompt { pub title: String, pub text: String, pub options: Vec<(String,String)> }
#[derive(Debug)]
pub enum Event { Prompt(Prompt), Summary(Vec<(String,String)>, String), Log(String), LogAvailable, Staged(String), TransactionApproved, Progress(String, i32), Finished(bool, String) }
#[derive(Debug)]
pub enum Reply { Answer(String), Stop }
const LIMIT: usize = 2 * 1024 * 1024;
const DEMO: [&str; 3] = [
    r#"<prompt id="1"><description>Problem with installed alien_gui-2.0.0-0.x86_64.
Solution 1: replace with alien_gui-2.0.0-1.1 from obs://build.opensuse.org/home:bjarte_k.
Solution 2: keep the installed package.</description><text>Choose a solution.</text><option value="1" desc="Change vendor and update"/><option value="2" desc="Keep installed package"/><option value="c" desc="Cancel"/></prompt>"#,
    r#"<prompt id="0"><description>Example transaction: review planned changes. No actual installation takes place in this demo.</description><text>Continue?</text><option value="y" desc="Continue"/><option value="n" desc="Decline"/></prompt>"#,
    r#"<prompt id="10"><description>SIMULATED license text, not an actual NVIDIA license.</description><text>Do you accept the example license?</text><option value="y" desc="Accept"/><option value="n" desc="Decline"/></prompt>"#,
];
// Zypper emits the license as a complete info message immediately before prompt 10.
// Fail closed if the message does not match that upstream format.
fn license_text(message: &str) -> bool {
    let Some((intro, body)) = message.split_once("\n\n") else { return false; };
    intro.starts_with("In order to install '") && intro.ends_with("following license agreement:") && !body.trim().is_empty()
}
fn parse_prompt_mode(xml: &str, context: &str, demo: bool, real: bool) -> Result<Prompt,String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Invalid prompt XML: {e}"))?;
    let node = doc.root_element();
    if !node.has_tag_name("prompt") { return Err("Unexpected XML element".into()); }
    let id = node.attribute("id").unwrap_or("");
    let title = match id { "0" => "Confirm planned changes", "1" => "Choose a package solution", "10" => "License agreement", "11"|"13"|"14"|"15"|"16"|"17"|"18" => "Repository signature requires attention", "4"|"5"|"6"|"7"|"8"|"21" if real => "Package operation error", "24" if real => "File conflict — cannot proceed", _ => return Err(format!("Unsupported prompt ID {id}. No answer sent. Use Konsole.")) };
    let trust = matches!(id,"11"|"13"|"14"|"15"|"16"|"17"|"18");
    let license_verified = demo || license_text(context);
    let mut body = if id == "1" { String::new() } else { context.to_owned() };
    for n in node.children().filter(|n| n.has_tag_name("description") || n.has_tag_name("text")) {
        body.push('\n'); body.push_str(n.text().unwrap_or(""));
    }
    if trust && real { body.push_str("\n\nSignature approval is blocked. Reject and review the key separately."); }
    if trust && !real { body.push_str("\n\nReview the key information and fingerprint above if Zypper supplied them. No trust answer can be sent here. Stop the preview and review the key in Konsole."); }
    if id == "10" && !license_verified { body.push_str("\n\nComplete license text could not be identified. Acceptance is disabled. Stop the test and use Konsole."); }
    let mut options = Vec::new();
    for n in node.children().filter(|n| n.has_tag_name("option")) {
        let value = n.attribute("value").unwrap_or("");
        // Only explicit y/n and advertised solver choices; never accept trust prompts.
        let allowed = match id { "0" => matches!(value,"y"|"n"), "10" => value == "n" || (value == "y" && license_verified), "1" => (value.len() <= 5 && value.as_bytes().first().is_some_and(|b| matches!(*b, b'1'..=b'9')) && value.bytes().all(|b| b.is_ascii_digit())) || matches!(value,"s"|"r"|"c"|"d"), "4"|"5"|"6"|"7"|"8"|"21" if real => matches!(value,"a"|"r"), "14" if real => value == "r", "18" if real => value == "discard", "11"|"13"|"15"|"16"|"17"|"24" if real => value == "n", _ => false };
        if allowed && !options.iter().any(|(v,_)| v == value) {
            let desc = n.attribute("desc").unwrap_or("");
            let prefix = format!("Solution {value}:");
            let solution = node.children().find(|n| n.has_tag_name("description")).and_then(|n| n.text()).and_then(|text| text.lines().find_map(|line| line.trim().strip_prefix(&prefix))).map(str::trim);
            let label = if real && matches!(id,"4"|"5"|"6"|"7"|"8"|"21") { if value == "a" { "Abort through Zypper".into() } else { "Retry through Zypper".into() } } else if real && trust { "Reject / discard — do not trust".into() } else if real && id == "24" { "Decline file conflict override".into() } else if id == "10" { if value == "y" { "Accept displayed license for this dry-run".into() } else { "Decline license".into() } } else if id == "0" && !demo { if value == "y" { "Continue dry-run — no package changes".into() } else { "Cancel preview".into() } } else if let Some(solution) = solution { format!("Solution {value}: {}", solution.replace("deinstallation of ", "Remove ").replace("break ", "Keep ").replace(" by ignoring some of its dependencies", " — ignore missing dependencies (may cause problems)")) } else if desc.is_empty() { value.to_owned() } else { desc.to_owned() };
            options.push((value.to_owned(),label));
        }
    }
    if (!trust && id != "10" && options.is_empty()) || options.len() > 100 { return Err("No supported answer options. Use Konsole.".into()); }
    // Single-line solver solutions are already displayed in the radio rows.
    // Keep multiline descriptions intact so no dependency detail is hidden.
    if id == "1" {
        if let Some(description) = node.children().find(|n| n.has_tag_name("description")).and_then(|n| n.text()) {
            let lines: Vec<_> = description.lines().collect();
            if let Some(first) = lines.iter().position(|line| line.trim_start().starts_with("Solution ")) {
                let all_single = lines[first..].iter().filter(|line| !line.trim().is_empty()).all(|line| {
                    let Some((value, _)) = line.trim().strip_prefix("Solution ").and_then(|s| s.split_once(':')) else { return false; };
                    options.iter().any(|(v, _)| v == value)
                });
                if all_single {
                    body = lines[..first].join("\n");
                    if let Some(text) = node.children().find(|n| n.has_tag_name("text")).and_then(|n| n.text()) {
                        body.push('\n'); body.push_str(text);
                    }
                }
            }
        }
    }
    Ok(Prompt { title: title.into(), text: body, options })
}

fn parse_prompt(xml: &str, context: &str, demo: bool) -> Result<Prompt,String> { parse_prompt_mode(xml, context, demo, false) }

fn format_bytes(n: u64) -> String {
    if n >= 1024*1024*1024 { format!("{:.1} GiB", n as f64 / 1073741824.0) }
    else if n >= 1024*1024 { format!("{:.1} MiB", n as f64 / 1048576.0) }
    else if n >= 1024 { format!("{:.1} KiB", n as f64 / 1024.0) }
    else { format!("{n} B") }
}
fn parse_summary(xml: &str) -> Result<(Vec<(String,String)>, String),String> {
    let doc = roxmltree::Document::parse(xml.trim()).map_err(|e| format!("Invalid package summary: {e}"))?;
    let root = doc.root_element();
    if !root.has_tag_name("install-summary") { return Err("Unexpected package summary".into()); }
    let mut rows = Vec::new();
    for group in root.children().filter(|n| n.is_element()) {
        let name = group.tag_name().name();
        let label = match name { "to-install" => "Install", "to-upgrade" => "Update", "to-remove" => "Remove", "to-downgrade" => "Downgrade", "to-reinstall" => "Reinstall", "to-change-vendor" => "Vendor change", "to-change-arch" | "to-change-architecture" => "Architecture change", _ => name };
        for item in group.descendants().filter(|n| n.has_tag_name("solvable")) {
            rows.push((label.to_owned(), format!("{} {} {}", item.attribute("name").unwrap_or("(unknown)"), item.attribute("edition").unwrap_or(""), item.attribute("arch").unwrap_or(""))));
        }
    }
    let size = root.attribute("download-size").and_then(|v| v.parse::<u64>().ok()).map(format_bytes).unwrap_or_else(|| "Unknown".into());
    Ok((rows, size))
}
fn ask(p: Prompt, tx: &Sender<Event>, rx: &Receiver<Reply>) -> Result<String,String> {
    let allowed = p.options.iter().map(|(v,_)| v.clone()).collect::<Vec<_>>();
    tx.send(Event::Prompt(p)).map_err(|_| "Window closed")?;
    match rx.recv_timeout(Duration::from_secs(300)) {
        Ok(Reply::Answer(v)) if allowed.contains(&v) => Ok(v),
        Ok(Reply::Answer(_)) => Err("Invalid answer; stopped without sending it".into()),
        Ok(Reply::Stop) => Err("Preview cancelled by user".into()),
        Err(RecvTimeoutError::Timeout) => Err("Timed out waiting for your answer".into()),
        Err(RecvTimeoutError::Disconnected) => Err("Preview interrupted: window closed".into()),
    }
}
fn simulate(tx: &Sender<Event>, rx: &Receiver<Reply>) -> Result<String,String> {
    for xml in DEMO {
        let p = parse_prompt(xml,"",true)?;
        let answer = ask(p,tx,rx)?;
        if answer == "n" || answer == "c" { return Ok("Simulation declined. No changes made.".into()); }
        tx.send(Event::Log(format!("Selected {answer} in simulation."))).map_err(|_| "Window closed")?;
    }
    Ok("Simulation completed. No system changes made.".into())
}
// ZYPPER_EXIT_ZYPP_LOCKED: another process owns the package manager lock.
pub const LOCKED_MESSAGE_PREFIX: &str = "Another process is using the package manager (Zypper exit status 7).";

fn locked_message(real: bool, committed: bool, log_path: &str) -> String {
    let guidance = "Wait for any active package operation to finish. Close other package managers (such as Myrlyn or Discover), then return and start the operation again.";
    let outcome = if real && committed {
        "The transaction was already approved. Check Package history and the transaction log before retrying; partial changes may exist."
    } else if real {
        "No package transaction was approved."
    } else {
        "No packages were installed or removed by this preview."
    };
    let details = if real && !log_path.is_empty() { format!("\n\nLog: {log_path}") } else { String::new() };
    format!("{LOCKED_MESSAGE_PREFIX}\n\n{outcome}\n\n{guidance}{details}")
}

pub const NO_UPDATES_MESSAGE: &str = "Zypper found no updates or other package changes in the available repository data.";

fn no_updates(verb: &str, code: i32, empty_plan: bool, stopped: bool, declined: bool, committed: bool) -> bool {
    matches!(verb, "dup" | "up" | "update" | "live-dup" | "live-up")
        && code == 0 && empty_plan && !stopped && !declined && !committed
}

fn staged_display(info: &str) -> String {
    if let Some((identity, rest)) = info.split_once("; SHA-256 ") {
        if let Some((_, publisher)) = rest.split_once("; ") {
            return format!("{identity} — {publisher}");
        }
    }
    info.to_owned()
}

fn live(verb: &str, target: &str, tx: &Sender<Event>, rx: &Receiver<Reply>) -> Result<String,String> {
    if !crate::package_variant::MODES.contains(&verb.strip_prefix("live-").unwrap_or(verb)) && !matches!(verb,"dup"|"up"|"update"|"verify"|"install"|"remove"|"reinstall"|"rpm"|"live-install"|"live-remove"|"live-reinstall"|"live-verify" | "live-rpm" | "live-dup" | "live-up") { return Err("Unsupported preview command".into()); }
    let real = verb.starts_with("live-");
    let (reservation, mut child, mut input, stdout) = crate::admin_session::take_lab(verb, target)?;
    enum Frame { Line(String), LogPath(String), Staged(String), LocalNoKey, Check(String), End(i32) }
    let (line_tx,line_rx) = mpsc::sync_channel::<Result<Frame,String>>(64);
    let reader_thread = std::thread::spawn(move || {
        let mut reader = stdout;
        let mut pending = Vec::<u8>::new();
        let read_result = (|| -> Result<(),String> {
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).map_err(|e| e.to_string())? == 0 {
                    return Err("Helper closed without completing the preview. Unlock administrator again.".into());
                }
                if let Some(value) = header.strip_prefix("DATA ") {
                    let len = value.trim().parse::<usize>().map_err(|_| "Invalid data frame")?;
                    if len == 0 || len > 8192 { return Err("Invalid data frame size".into()); }
                    let mut bytes = vec![0; len];
                    reader.read_exact(&mut bytes).map_err(|e| e.to_string())?;
                    pending.extend_from_slice(&bytes);
                    while let Some(pos) = pending.iter().position(|b| *b == b'\n') {
                        let bytes: Vec<_> = pending.drain(..=pos).collect();
                        if bytes.len() > LIMIT { return Err("XML line too large".into()); }
                        let line = String::from_utf8(bytes).map_err(|e| e.to_string())?;
                        line_tx.send(Ok(Frame::Line(line))).map_err(|_| "Preview stopped")?;
                    }
                    if pending.len() > LIMIT { return Err("XML line too large".into()); }
                } else if real && header.starts_with("LOG ") {
                    line_tx.send(Ok(Frame::LogPath(header[4..].trim().to_owned()))).map_err(|_| "Window closed")?;
                } else if real && header.starts_with("STAGED ") {
                    line_tx.send(Ok(Frame::Staged(header[7..].trim().to_owned()))).map_err(|_| "Window closed")?;
                } else if real && header.trim() == "LOCAL_NOKEY" {
                    line_tx.send(Ok(Frame::LocalNoKey)).map_err(|_| "Window closed")?;
                } else if real && header.starts_with("CHECK ") {
                    line_tx.send(Ok(Frame::Check(header[6..].trim().to_owned()))).map_err(|_| "Window closed")?;
                } else if let Some(value) = header.strip_prefix("END ") {
                    let rc = value.trim().parse::<i32>().map_err(|_| "Invalid completion frame")?;
                    if !pending.is_empty() {
                        let line = String::from_utf8(std::mem::take(&mut pending)).map_err(|e| e.to_string())?;
                        line_tx.send(Ok(Frame::Line(line))).map_err(|_| "Preview stopped")?;
                    }
                    line_tx.send(Ok(Frame::End(rc))).map_err(|_| "Preview stopped")?;
                    return Ok(());
                } else { return Err("Invalid helper frame".into()); }
            }
        })();
        if let Err(e) = read_result { let _ = line_tx.send(Err(e)); }
        reader
    });
    let mut ended = false;
    let mut stop_requested = false;
    let mut committed = false;
    let mut log_path = String::new();
    let mut staged_info = String::new();
    let mut installed_check = String::new();
    let mut local_nokey = false;
    let result = (|| -> Result<String,String> {
        let mut plan_ready = false; let mut empty_plan = false; let mut declined = false; let mut summary = String::new(); let mut fragment = String::new(); let mut context = String::new(); let mut message_xml = String::new(); let mut last_message = String::new(); let mut last = Instant::now();
        loop {
            match rx.try_recv() {
                Ok(Reply::Stop) if !stop_requested && !committed => {
                    input.write_all(b"STOP\n").and_then(|_| input.flush()).map_err(|e| e.to_string())?;
                    stop_requested = true; last = Instant::now();
                },
                Ok(Reply::Stop) => {},
                Ok(Reply::Answer(_)) => return Err("Unexpected answer; preview stopped".into()),
                Err(mpsc::TryRecvError::Disconnected) => return Err("Preview interrupted: window closed".into()),
                Err(mpsc::TryRecvError::Empty) => {}
            }
            if !committed && last.elapsed() > Duration::from_secs(90) { return Err("No output for 90 seconds. The preview was stopped; use the standard preview or Konsole.".into()); }
            match line_rx.recv_timeout(Duration::from_millis(150)) {
                Err(RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("Output reader disconnected".into()),
                Ok(Err(e)) => return Err(e),
                Ok(Ok(Frame::LogPath(path))) => { let _ = tx.send(Event::Log(format!("Private supervisor log: {path}"))); let _ = tx.send(Event::LogAvailable); log_path = path; },
                Ok(Ok(Frame::Staged(info))) => { let _ = tx.send(Event::Log(format!("Staged RPM: {info}"))); let _ = tx.send(Event::Staged(staged_display(&info))); staged_info = info; },
                Ok(Ok(Frame::LocalNoKey)) => { local_nokey = true; },
                Ok(Ok(Frame::Check(info))) => { let _ = tx.send(Event::Log(info.clone())); installed_check = info; },
                Ok(Ok(Frame::End(code))) => {
                    ended = true;
                    if no_updates(verb, code, empty_plan && summary.is_empty() && fragment.is_empty() && message_xml.is_empty(), stop_requested, declined, committed) {
                        let details = if real && !log_path.is_empty() { format!("\n\nLog: {log_path}") } else { String::new() };
                        return Ok(format!("{NO_UPDATES_MESSAGE}\n\nNo packages were installed, updated or removed.{details}"));
                    }
                    if real {
                        return if code == -1000 || stop_requested || (declined && !committed) { Err("Transaction cancelled by user before approval. Administrator session remains unlocked.".into()) }
                        else if code == 7 { Err(locked_message(true, committed, &log_path)) }
                        else if code == 0 && committed && declined { Err(format!("Transaction ended after a declined question. Check Package history for partial changes. Log: {log_path}")) }
                        else if code == 0 && committed { Ok(format!("Zypper completed successfully (exit 0). Check Package history for actual changes. {installed_check} Log: {log_path}")) }
                        else if code == 0 { Ok(format!("Zypper completed without final transaction approval. No approved transaction was requested. {installed_check} Log: {log_path}")) }
                        else { Err(format!("Transaction ended with exit status {code}. Check Package history before retrying; partial changes may exist. Log: {log_path}")) };
                    }
                    return if code == -1000 { Err("Preview cancelled by user. Administrator session remains unlocked.".into()) }
                    else if stop_requested { Err("Preview cancelled by user (operation had already ended). Administrator session remains unlocked.".into()) }
                    else if declined { Err("Preview cancelled by user. Administrator session remains unlocked.".into()) }
                    else if code == 7 { Err(locked_message(false, false, "")) }
                    else if code == 0 { Ok("Dry-run completed. No packages were installed or removed. Administrator session remains unlocked.".into()) }
                    else { Err(format!("Dry-run did not complete (exit status {code}). No real transaction was requested. See raw output or use Konsole.")) };
                },
                Ok(Ok(Frame::Line(line))) => {
                    last = Instant::now();
                    if real && committed && fragment.is_empty() && message_xml.is_empty() && summary.is_empty() {
                        if let Ok(doc) = roxmltree::Document::parse(line.trim()) {
                            let n = doc.root_element();
                            if matches!(n.tag_name().name(), "progress" | "download-progress" | "install-progress" | "message") {
                                let label = n.attribute("name").or_else(|| n.attribute("id")).unwrap_or("");
                                let value = n.attribute("value").unwrap_or("");
                                let text = n.text().unwrap_or("");
                                let percent = if n.tag_name().name() != "message" { value.parse::<i32>().ok().filter(|v| (0..=100).contains(v)).unwrap_or(-1) } else { -1 };
                                let _ = tx.send(Event::Progress(format!("{} {} {}", label, value, text).trim().to_owned(), percent));
                            }
                        }
                    }
                    if stop_requested { let _ = tx.send(Event::Log(line.trim_end().to_owned())); continue; }
                    if fragment.is_empty() {
                        if message_xml.is_empty() && (!summary.is_empty() || line.contains("<install-summary")) {
                            empty_plan = false;
                            summary.push_str(&line);
                            if summary.len() > LIMIT { return Err("Package summary too large. Use Konsole.".into()); }
                            let _ = tx.send(Event::Log(line.trim_end().to_owned()));
                            if summary.contains("</install-summary>") || summary.trim_end().ends_with("/>") && roxmltree::Document::parse(&summary).is_ok() {
                                let (rows, size) = parse_summary(&summary)?;
                                plan_ready = !rows.is_empty();
                                // Only a parsed, explicitly zero-size empty plan is evidence of no updates.
                                empty_plan = rows.is_empty() && size == "0 B";
                                context.push_str(if real { "\nPlanned real package changes:\n" } else { "\nPlanned package changes (dry-run only):\n" });
                                for (kind, name) in &rows { context.push_str(&format!("{kind}: {name}\n")); }
                                context.push_str(&format!("Download: {size}\n"));
                                let _ = tx.send(Event::Summary(rows, size));
                                summary.clear();
                            }
                            continue;
                        }
                        if message_xml.is_empty() && line.trim_start().starts_with("<prompt ") { fragment.push_str(line.trim_start()); }
                        else {
                            if !message_xml.is_empty() || line.trim_start().starts_with("<message") {
                                message_xml.push_str(&line);
                                if message_xml.len() > LIMIT { return Err("Message too large. Use Konsole.".into()); }
                                if let Ok(doc) = roxmltree::Document::parse(message_xml.trim()) {
                                    let n = doc.root_element();
                                    if n.has_tag_name("message") {
                                        last_message = n.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect::<Vec<_>>().join("");
                                        if context.len() + last_message.len() > LIMIT { return Err("Preview output exceeds lab limit. Use Konsole.".into()); }
                                        context.push_str(&last_message); context.push('\n');
                                    }
                                    message_xml.clear();
                                }
                            }
                            let _ = tx.send(Event::Log(line.trim_end().to_owned())); continue;
                        }
                    } else { fragment.push_str(&line); }
                    if fragment.len() > LIMIT { return Err("Prompt too large".into()); }
                    if let Some(end) = fragment.find("</prompt>") {
                        let _ = tx.send(Event::Log(fragment[..end+9].to_owned()));
                        let xml = &fragment[..end+9];
                        let prompt_doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
                        let prompt_context = if prompt_doc.root_element().attribute("id") == Some("10") { &last_message } else { &context };
                        let id = prompt_doc.root_element().attribute("id").unwrap_or("");
                        empty_plan = false;
                        if id == "1" { plan_ready = false; }
                        let mut prompt = parse_prompt_mode(xml, prompt_context, false, real)?;
                        if verb == "live-rpm" && !staged_info.is_empty() { prompt.text = format!("Selected local RPM: {}\n\n{}", staged_display(&staged_info), prompt.text); }
                        if real {
                            if committed {
                                prompt.options.retain(|(v,_)| (matches!(id,"0"|"10"|"11"|"13"|"15"|"16"|"17"|"24") && v == "n") || (id == "1" && v == "c") || (matches!(id,"4"|"5"|"6"|"7"|"8"|"21") && matches!(v.as_str(),"a"|"r")) || (id == "14" && v == "r") || (id == "18" && v == "discard"));
                                if prompt.options.is_empty() { return Err("Unsupported prompt after approval. Transaction supervisor will preserve Zypper; consult its log before doing anything else.".into()); }
                                if local_nokey && verb == "live-rpm" && staged_info.ends_with("UNVERIFIED PUBLISHER") && id == "4" {
                                    prompt.title = "Unknown publisher".into();
                                    prompt.text = "The signing key for the selected local RPM is missing. Only continue if you trust the download source. Software can make changes to your system.".into();
                                    prompt.options = vec![("a".into(), "Cancel installation".into()), ("i".into(), "Install anyway — only this RPM".into())];
                                }
                            } else if id == "0" {
                                if !plan_ready { prompt.options.retain(|(v,_)| v == "n"); }
                                for (v,label) in &mut prompt.options { *label = if v == "y" { if verb == "live-rpm" && staged_info.ends_with("UNVERIFIED PUBLISHER") { "Install anyway — apply planned changes".into() } else { "Apply changes to system".into() } } else { "Cancel transaction".into() }; }
                            } else if id == "10" {
                                for (v,label) in &mut prompt.options { if v == "y" { *label = "Accept displayed license for real installation".into(); } }
                            }
                        }
                        local_nokey = false;
                        let answer = match ask(prompt,tx,rx) {
                            Ok(answer) => answer,
                            Err(e) if e == "Preview cancelled by user" && !committed => {
                                input.write_all(b"STOP\n").and_then(|_| input.flush()).map_err(|e| e.to_string())?;
                                stop_requested = true; last = Instant::now(); continue;
                            },
                            Err(e) => return Err(e),
                        };
                        if matches!(answer.as_str(), "c" | "n") || (committed && matches!(id, "4"|"5"|"6"|"7"|"8"|"21") && answer == "a") || (committed && id == "14" && answer == "r") || (committed && id == "18" && answer == "discard") { declined = true; }
                        if real && id == "0" && answer == "y" {
                            committed = true;
                            let _ = tx.send(Event::TransactionApproved);
                        }
                        writeln!(input,"{answer}").and_then(|_| input.flush()).map_err(|e| format!("Could not send answer: {e}. The helper or Zypper closed the connection. See raw output and the launching terminal."))?;
                        fragment.clear(); context.clear(); last_message.clear(); message_xml.clear(); last = Instant::now();
                    }
                }
            }
        }
    })();
    drop(line_rx);
    if ended {
        match reader_thread.join() {
            Ok(mut reader) => {
                let mut ack = String::new();
                let resumed = input.write_all(b"ACK\n").and_then(|_| input.flush()).is_ok()
                    && reader.read_line(&mut ack).is_ok() && ack.trim() == "RESUMED";
                if !resumed { drop(input); drop(reader); let _ = child.wait(); return Err("Preview ended but administrator session could not be resumed. Unlock again.".into()); }
                reservation.restore(child, input, reader);
            },
            Err(_) => { drop(input); let _ = child.wait(); return Err("Preview reader failed. Unlock administrator again.".into()); }
        }
    } else {
        // On cancellation, malformed output or timeout, close the pipe first.
        // The helper terminates and reaps the PTY child before exiting.
        drop(input);
        if real && committed {
            // Do not wait indefinitely or kill the supervisor after approval.
            // Dropping the handles does not terminate either process.
            drop(reader_thread); drop(child);
            return Err(format!("Transaction connection lost after approval. Outcome unknown; supervisor must be allowed to finish. Check Package history and root log {log_path} before retrying."));
        }
        let _ = reader_thread.join();
        let _ = child.wait();
    }
    result
}
pub fn run(mode: String, target: String, tx: Sender<Event>, rx: Receiver<Reply>) {
    let result = if mode == "demo" { simulate(&tx,&rx) } else { live(&mode,&target,&tx,&rx) };
    let event = match result { Ok(message) => Event::Finished(true, message), Err(message) => Event::Finished(false, message) };
    let _ = tx.send(event);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locked_messages_distinguish_preview_and_approval() {
        let preview = locked_message(false, false, "");
        let before = locked_message(true, false, "/var/log/example.log");
        let after = locked_message(true, true, "/var/log/example.log");
        for message in [&preview, &before, &after] {
            assert!(message.starts_with(LOCKED_MESSAGE_PREFIX));
            assert!(message.contains("Myrlyn"));
            assert!(message.contains("Wait for any active package operation to finish"));
        }
        assert!(preview.contains("No packages were installed or removed by this preview"));
        assert!(before.contains("No package transaction was approved"));
        assert!(before.contains("/var/log/example.log"));
        assert!(after.contains("partial changes may exist"));
        assert!(after.contains("Check Package history"));
        assert!(after.contains("/var/log/example.log"));
        assert!(!after.contains("No package transaction was approved"));
    }
    #[test]
    fn no_updates_requires_successful_empty_update_plan() {
        for verb in ["dup", "up", "update", "live-dup", "live-up"] {
            assert!(no_updates(verb, 0, true, false, false, false));
        }
        for verb in ["install", "live-remove", "verify", "live-verify", "demo"] {
            assert!(!no_updates(verb, 0, true, false, false, false));
        }
        assert!(!no_updates("live-dup", 7, true, false, false, false));
        assert!(!no_updates("live-dup", 106, true, false, false, false));
        assert!(!no_updates("live-dup", 0, false, false, false, false));
        assert!(!no_updates("live-dup", 0, true, true, false, false));
        assert!(!no_updates("live-dup", 0, true, false, true, false));
        assert!(!no_updates("live-dup", 0, true, false, false, true));
        let (rows, size) = parse_summary(r#"<install-summary download-size="0"/>"#).unwrap();
        assert!(rows.is_empty());
        assert_eq!(size, "0 B");
    }
    #[test] fn real_error_choices_are_restricted() {
        let p = parse_prompt_mode(r#"<prompt id="7"><option value="a"/><option value="r"/><option value="i"/></prompt>"#, "", false, true).unwrap();
        assert_eq!(p.options.iter().map(|(v,_)| v.as_str()).collect::<Vec<_>>(), vec!["a", "r"]);
        let p = parse_prompt_mode(r#"<prompt id="14"><option value="r"/><option value="t"/><option value="a"/></prompt>"#, "", false, true).unwrap();
        assert_eq!(p.options.len(), 1); assert_eq!(p.options[0].0, "r");
    }
    #[test] fn summary_fixture() { let s = parse_summary(r#"<install-summary download-size="100"><to-remove><solvable name="outlook-for-linux" edition="1.3.13-1" arch="x86_64"/></to-remove></install-summary>"#).unwrap(); assert_eq!(s.0[0].0,"Remove"); assert!(s.0[0].1.contains("outlook-for-linux")); assert_eq!(s.1,"100 B"); }
    #[test] fn summary_distinct_changes() {
        let xml = r#"<install-summary download-size="0"><to-downgrade><solvable name="a"/></to-downgrade><to-reinstall><solvable name="b"/></to-reinstall><to-change-vendor><solvable name="c"/></to-change-vendor><to-change-arch><solvable name="d"/></to-change-arch></install-summary>"#;
        let (rows, _) = parse_summary(xml).unwrap();
        assert_eq!(rows.iter().map(|(kind,_)|kind.as_str()).collect::<Vec<_>>(), vec!["Downgrade", "Reinstall", "Vendor change", "Architecture change"]);
    }
    #[test] fn unknown_prompt_blocked() { assert!(parse_prompt("<prompt id='999'><option value='y'/></prompt>","",false).is_err()); }
    #[test] fn solver_choices() { let p=parse_prompt(DEMO[0],"",true).unwrap(); assert_eq!(p.options.len(),3); assert_eq!(p.options[0].0,"1"); }
    #[test] fn real_solver_fixture() {
        let xml = r#"<prompt id="1"><description>Problem: 1: nothing provides &apos;libuuid&apos; needed by the installed outlook-for-linux-1.3.13-1.x86_64
 Solution 1: deinstallation of outlook-for-linux-1.3.13-1.x86_64
 Solution 2: break outlook-for-linux-1.3.13-1.x86_64 by ignoring some of its dependencies
</description><text>Choose from above solutions by number or skip, retry or cancel</text><option value="1" desc="Choose solution 1"/><option value="2" desc="Choose solution 2"/><option value="s" desc="Skip problem and continue."/><option value="r" desc="Retry solving immediately."/><option default="1" value="c" desc="Choose no solution and cancel."/><option value="d" desc="Toggle show detailed conflict information."/></prompt>"#;
        let p = parse_prompt(xml,"",false).unwrap();
        assert_eq!(p.options.len(),6);
        assert!(p.text.contains("'libuuid'"));
        assert!(p.options[0].1.contains("Remove outlook-for-linux"));
        assert!(!p.text.contains("Solution 1:"));
        assert_eq!(p.options[4].0,"c");
    }
    #[test] fn actual_license_blocked() { assert!(!parse_prompt(DEMO[2],"",false).unwrap().options.iter().any(|(v,_)| v == "y")); }
    #[test] fn trust_blocked() { assert!(parse_prompt("<prompt id='14'><option value='a'/></prompt>","",false).unwrap().options.is_empty()); }
    #[test] fn complete_license() { let text = "In order to install 'demo', you must agree to terms of the following license agreement:\n\nExample terms."; let p = parse_prompt(DEMO[2],text,false).unwrap(); assert!(p.options.iter().any(|(v,_)| v == "y")); assert!(p.text.contains("Example terms.")); assert_eq!(format_bytes(17245683), "16.4 MiB"); }
    #[test] fn entities_decoded() { let p=parse_prompt("<prompt id='0'><text>A &amp; B</text><option value='y' desc='Yes'/></prompt>","",false).unwrap(); assert!(p.text.contains("A & B")); }
}
