use slint::{ComponentHandle, ModelRc, VecModel};
use std::{path::PathBuf, process::Command, rc::Rc, sync::{Arc, Mutex}};
slint::include_modules!();
mod rpm_inspect;
mod changes;
mod admin_session;
mod review_summary;
mod interactive;
mod package_size;
mod package_sort;
mod package_variant;

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("zypper-gui-slint/theme"))
}
fn search(query: &str, filter: i32) -> Result<(Vec<[String; 5]>, bool), String> {
    let mut cmd = Command::new("/usr/bin/zypper");
    cmd.env("LC_ALL", "C.UTF-8").args(["--non-interactive", "--no-refresh", "--xmlout", "search", "--details", "--type", "package"]);
    if filter == 2 { cmd.arg("--installed-only"); } else if filter == 1 { cmd.arg("--not-installed-only"); }
    let out = cmd.arg("--").arg(query).output().map_err(|e| e.to_string())?;
    let code = out.status.code().unwrap_or(-1);
    let xml = std::str::from_utf8(&out.stdout).map_err(|e| format!("Invalid UTF-8 in Zypper output: {e}"))?;
    parse_search_result(code, xml, &String::from_utf8_lossy(&out.stderr))
}
fn parse_search_result(code: i32, xml: &str, stderr: &str) -> Result<(Vec<[String; 5]>, bool), String> {
    if code == 104 { return Ok((vec![], false)); }
    if code == 106 {
        return parse(xml).map(|rows| (rows, true)).map_err(|_| "Some repositories were skipped (106). No valid package list was returned. Use Refresh repositories and search again.".into());
    }
    if code != 0 { return Err(format!("Zypper exit status {code} — {stderr}")); }
    parse(xml).map(|rows| (rows, false))
}
fn parse(xml: &str) -> Result<Vec<[String; 5]>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("XML: {e}"))?;
    if !doc.descendants().any(|n| n.has_tag_name("search-result")) { return Err("No search-result in Zypper output".into()); }
    Ok(doc.descendants().filter(|n| n.has_tag_name("solvable") && n.attribute("kind") == Some("package"))
        .map(|n| ["name", "edition", "arch", "repository", "status"].map(|k| n.attribute(k).unwrap_or("").to_owned())).collect())
}
// Read-only commands; no pkexec and no repository refresh.
fn admin_rows(page: i32, all: bool) -> Result<Vec<[String; 4]>, String> {
    let args: &[&str] = if page == 4 { &["repos", "--details"] } else { &["locks"] };
    let out = Command::new("/usr/bin/zypper").env("LC_ALL", "C.UTF-8")
        .args(["--non-interactive", "--no-refresh"]).args(args).output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err(format!("Zypper: {} — {} {}", out.status, String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout))); }
    parse_admin(&String::from_utf8_lossy(&out.stdout), page, all)
}
fn parse_admin(text: &str, page: i32, all: bool) -> Result<Vec<[String; 4]>, String> {
    let mut rows = Vec::new();
    let mut header = false;
    for line in text.lines() {
        let fields: Vec<_> = line.split('|').map(str::trim).collect();
        if fields.first() == Some(&"#") { header = true; continue; }
        if fields.first().and_then(|v| v.parse::<u32>().ok()).is_none() { continue; }
        if page == 4 {
            if fields.len() < 10 || !matches!(fields[3], "Yes" | "No") { return Err("Unexpected repository table format".into()); }
            if !all && fields[3] != "Yes" { continue; }
            rows.push([fields[1].into(), fields[7].into(), if fields[3] == "Yes" { "Enabled".into() } else { "Disabled".into() }, format!("Name: {}\nPriority: {}    ·    Type: {}\nGPG check: {}    ·    Automatic refresh: {}\nRepository address: {}", fields[2], fields[7], fields[8], fields[4], fields[5], fields[9])]);
        } else {
            if fields.len() < 4 { return Err("Unexpected package lock table format".into()); }
            rows.push([fields[1].into(), format!("{} / {}", fields[2], fields[3]), "Locked".into(), line.trim().into()]);
        }
    }
    if !header && !text.lines().any(|l| l.contains("No locks") || l.contains("There are no locks") || l.contains("No repositories") || l.contains("No repositories defined")) { return Err(format!("Unexpected Zypper output: {}", text.trim())); }
    Ok(rows)
}
fn system_info() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"');
    format!("{} · {}", name, std::env::consts::ARCH)
}
fn display_results(app: &MainWindow, rows: &[[String; 5]], limit: usize) {
    let shown: Vec<PackageRow> = rows.iter().take(limit).cloned().map(|[name, version, arch, repository, status]| PackageRow { name: name.into(), version: version.into(), arch: arch.into(), repository: repository.into(), status: status.into() }).collect();
    app.set_search_status(format!("{} results — showing {}", rows.len(), shown.len()).into());
    app.set_has_more(shown.len() < rows.len());
    app.set_results(ModelRc::from(Rc::new(VecModel::from(shown))));
    app.set_packages_loaded(true);
}
fn set_review_summary(app: &MainWindow, text: &str) {
    let s = review_summary::parse(text);
    app.set_review_upgrades(s.upgrades.into());
    app.set_review_new(s.new_packages.into());
    app.set_review_removals(s.removals.into());
    app.set_review_download(s.download.into());
    app.set_review_disk(s.disk.into());
    let lists = review_summary::review_lists(text).into_iter().map(slint::SharedString::from).collect::<Vec<_>>();
    app.set_review_lists(ModelRc::from(Rc::new(VecModel::from(lists))));
}
fn display_history(app: &MainWindow, rows: &[[String; 4]], query: &str) {
    let q = query.to_lowercase();
    let filtered = rows.iter().filter(|r| r[3].to_lowercase().contains(&q)).map(|r| AdminRow { first: r[0].clone().into(), second: r[1].clone().into(), third: r[2].clone().into(), detail: r[3].clone().into(), enabled: false }).collect::<Vec<_>>();
    app.set_history_text(format!("{} of {} package events (last 1000 log lines)", filtered.len(), rows.len()).into());
    app.set_history_rows(ModelRc::from(Rc::new(VecModel::from(filtered))));
}
// Read-only snapshot; do not infer completed changes from a dry-run.
fn rpm_snapshot() -> Option<std::collections::BTreeSet<String>> {
    let o = Command::new("/usr/bin/rpm").args(["-qa", "--qf", "%{NAME}\t%{EPOCH}:%{VERSION}-%{RELEASE}\t%{ARCH}\t%{INSTALLTIME}\n"]).output().ok()?;
    if !o.status.success() { return None; }
    Some(String::from_utf8(o.stdout).ok()?.lines().map(str::to_owned).collect())
}
fn reboot_needed() -> Option<bool> {
    match Command::new("/usr/bin/zypper").args(["--non-interactive", "--no-refresh", "needs-rebooting"]).output().ok()?.status.code()? {
        102 => Some(true), 0 => Some(false), _ => None
    }
}
fn driver_or_kernel(name: &str) -> bool {
    name == "kernel-default" || name == "kernel-longterm" || name == "kernel-preempt" || name.starts_with("nvidia-") || name.starts_with("libnvidia-") || name.contains("-kmp-")
}
fn selected_variant(app: &MainWindow, mode: &str, target: &str) -> bool {
    app.get_page() == 1 && app.get_packages_loaded() && !app.get_search_partial()
        && !app.get_selected_package().is_empty() && !target.is_empty()
        && if mode == "variant-remove" { app.get_selected_status().as_str() == "installed" && app.get_variant_remove().as_str() == target }
        else { app.get_variant_mode().as_str() == mode && app.get_variant_target().as_str() == target }
}

fn show_rpm(app: &MainWindow, r: rpm_inspect::Inspection, status: &str) {
    app.set_rpm_sha256(r.sha256.into()); app.set_rpm_path(r.path.into()); app.set_rpm_name(r.name.into());
    app.set_rpm_version(r.version.into()); app.set_rpm_arch(r.arch.into()); app.set_rpm_size(r.size.into());
    app.set_rpm_signature(r.signature.into()); app.set_rpm_signature_details(r.signature_details.into());
    app.set_rpm_install_policy(r.install_policy); app.set_rpm_integrity(r.integrity.into()); app.set_rpm_key_ids(r.key_ids.join(" ").into());
    app.set_rpm_details_open(false); app.set_rpm_compat(r.compat.into());
    app.set_rpm_installed(r.installed.into()); app.set_rpm_requires(r.requires.into());
    app.set_rpm_status(status.into());
}
// KDialog is a separate Wayland client, not a child of the Slint window.
// Temporarily hide the main window so it cannot obscure the file chooser.
fn begin_file_dialog(app: &MainWindow) -> bool {
    app.set_rpm_busy(true);
    if let Err(e) = app.hide() {
        app.set_rpm_busy(false);
        app.set_rpm_status(format!("Cannot open file chooser: {e}").into());
        return false;
    }
    true
}
fn restore_file_dialog(app: &MainWindow) {
    if let Err(e) = app.show() {
        eprintln!("Cannot restore Zypper GUI after file chooser: {e}");
        let _ = slint::quit_event_loop();
    }
}
fn main() -> Result<(), slint::PlatformError> {
    slint::BackendSelector::new().select()?;
    slint::set_xdg_app_id("io.github.bjarte_k.zypper_gui")?;
    let app = MainWindow::new()?;
    app.set_app_version(env!("CARGO_PKG_VERSION").into());
    app.set_flatpak_present(std::path::Path::new("/usr/bin/flatpak").is_file());
    let setting = |name: &str| config_path().and_then(|p| std::fs::read_to_string(p.with_file_name(name)).ok()).and_then(|s| s.trim().parse::<i32>().ok());
    let startup = setting("startup").filter(|n| matches!(n, 0 | 1 | 8)).unwrap_or(8);
    app.set_startup_page(startup); app.set_page(startup);
    app.set_flatpak_enabled(setting("flatpak") == Some(1));
    app.on_setting_changed(|name, value| { if matches!(name.as_str(), "startup" | "flatpak") { if let Some(p) = config_path().map(|p| p.with_file_name(name.as_str())) { let _ = std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(p, value.to_string())); } } });
    let weak = app.as_weak();
    app.on_flatpak_update(move || {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_change_busy() || app.get_review_open() || !app.get_flatpak_present() || !app.get_flatpak_enabled() { return; }
        app.set_change_busy(true); app.set_operation_status("Review Flatpak updates in Konsole…".into()); app.set_status_kind(0);
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let result = Command::new("/usr/bin/konsole").args(["--nofork", "-e", "/usr/bin/flatpak", "update"]).status();
            let _ = weak.upgrade_in_event_loop(move |app| { app.set_change_busy(false); app.set_operation_status(if result.is_ok() { "Flatpak terminal closed — check its output for the result" } else { "Unable to open Flatpak update" }.into()); app.set_status_kind(if result.is_ok() {0} else {2}); });
        });
    });
    let weak = app.as_weak();
    app.on_read_transaction_log(move || {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_lab_running() || app.get_admin_busy() || !app.get_session_active() || !app.get_lab_log_available() { return; }
        app.set_admin_busy(true);
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let result = admin_session::request(&["last-log".into()]);
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_admin_busy(false);
                match result {
                    Some(Ok((0, out, _))) => { app.set_lab_log(String::from_utf8_lossy(&out).into_owned().into()); app.set_lab_details(true); app.set_lab_log_status("Private transaction log loaded — select text to copy".into()); },
                    _ => { app.set_lab_log_status("Transaction log unavailable in this administrator session".into()); }
                }
            });
        });
    });
    let weak = app.as_weak();
    app.on_refresh_repositories(move |terminal| {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_lab_running() || app.get_change_busy() || app.get_admin_busy() || app.get_review_open() || app.get_busy() || app.get_session_busy() || app.get_rpm_busy() || app.get_history_busy() { return; }
        // For an installed helper, reuse the authenticated session. Terminal
        // retry is explicit; it is never automatic after a failed refresh.
        let terminal = terminal || !admin_session::available();
        let needs_auth = !terminal && !admin_session::active();
        app.set_change_busy(true); app.set_session_busy(needs_auth);
        app.set_refresh_failed(false); app.set_refresh_details_open(false); app.set_refresh_details("".into());
        app.set_operation_status(if terminal { "Refreshing repositories in Konsole…" } else { "Refreshing repositories…" }.into());
        app.set_status_kind(0);
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let result: Result<(i32, String), String> = if terminal {
                let refresh = changes::Changes { label: "Refresh repositories".into(), action: "Refresh".into(), args: vec!["refresh".into()], lock_row: None, variant: None };
                refresh.execute().map(|code| (code, "See the Konsole output for details.".into()))
            } else {
                admin_session::unlock().and_then(|()| {
                    let _ = weak.upgrade_in_event_loop(|app| {
                        app.set_session_busy(false); app.set_session_active(true);
                    });
                    let (code, out, err) = admin_session::request(&["refresh".into()])
                        .ok_or("Administrator session expired. Select Refresh repositories again.")??;
                    // Keep the tail of each stream for troubleshooting, bounded
                    // independently; lossy decoding handles truncated UTF-8.
                    let tail = |bytes: &[u8]| String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(8192)..]).into_owned();
                    Ok((code, format!("{}\n{}", tail(&out), tail(&err))))
                })
            };
            let active = admin_session::active();
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_session_busy(false); app.set_session_active(active);
                app.set_change_busy(false); app.set_packages_loaded(false); app.set_selected_package("".into()); app.set_selected_status("".into()); app.set_package_size("—".into()); app.set_package_summary("".into()); app.set_package_description("".into()); app.set_package_description_open(false); app.set_results(ModelRc::default()); app.set_has_more(false); app.set_search_partial(false); app.set_overview_updates("Not checked".into()); app.invoke_refresh_overview();
                let (message, kind) = match result {
                    Ok((0, _)) => ("Repositories refreshed".to_owned(), 1),
                    Ok((7, details)) => {
                        app.set_refresh_details(details.into());
                        ("Package manager is busy — wait for the other operation to finish and retry".to_owned(), 3)
                    }
                    Ok((code, details)) => {
                        app.set_refresh_details(details.into());
                        (format!("Repository refresh incomplete (exit status {code}) — review details before retrying"), 3)
                    }
                    Err(e) => {
                        app.set_refresh_details(e.into());
                        ("Repository refresh not completed — review details".to_owned(), 2)
                    }
                };
                app.set_refresh_failed(kind != 1);
                app.set_operation_status(message.into()); app.set_status_kind(kind);
                if app.get_page() == 1 { app.invoke_search(app.get_query(), app.get_package_filter()); }
            });
        });
    });
    app.set_session_available(admin_session::available());
    let weak = app.as_weak();
    app.on_toggle_session(move || {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_session_busy() || app.get_change_busy() || app.get_history_busy() { return; }
        let locking = app.get_session_active();
        app.set_session_busy(true);
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let result = if locking { admin_session::lock(); Ok(()) } else { admin_session::unlock() };
            let active = admin_session::active();
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_session_busy(false); app.set_session_active(active);
                match result {
                    Ok(()) => { app.set_operation_status(if active { "Administrator session active" } else { "Administrator session locked" }.into()); app.set_status_kind(0); },
                    Err(e) => { app.set_operation_status(e.into()); app.set_status_kind(2); }
                }
            });
        });
    });
    app.set_system_info(system_info().into());
    app.set_update_verb(changes::system_update_verb().unwrap_or("").into());
    let weak = app.as_weak();
    app.on_refresh_overview(move || {
        let weak = weak.clone();
        std::thread::spawn(move || {
            let installed = Command::new("/usr/bin/rpm").args(["-qa", "--qf", "%{NAME}\n"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).lines().count().to_string()).unwrap_or_else(|| "—".into());
            let repos = admin_rows(4, false).map(|r| r.len().to_string()).unwrap_or_else(|_| "—".into());
            let locks = admin_rows(5, true).map(|r| r.len().to_string()).unwrap_or_else(|_| "—".into());
            let _ = weak.upgrade_in_event_loop(move |app| { app.set_overview_installed(installed.into()); app.set_overview_repos(repos.into()); app.set_overview_locks(locks.into()); });
        });
    });
    app.invoke_refresh_overview();
    let weak = app.as_weak();
    std::thread::spawn(move || { if reboot_needed() == Some(true) { let _ = weak.upgrade_in_event_loop(|app| app.set_restart_recommended(true)); } });
    let timer = slint::Timer::default();
    let weak = app.as_weak();
    let mut frame = 0usize;
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(120), move || {
        if let Some(app) = weak.upgrade() {
            if !app.get_session_busy() { app.set_session_active(admin_session::active()); }
            let active = (app.get_lab_running() && !app.get_lab_waiting()) || app.get_session_busy() || app.get_change_busy() || app.get_busy() || app.get_admin_busy() || app.get_rpm_busy() || app.get_history_busy();
            frame = (frame + 1) % 8;
            app.set_activity_frame(if active { frame as i32 } else { 0 });
            app.set_activity_glyph(if active { ["◐", "◓", "◑", "◒", "◐", "◓", "◑", "◒"][frame] } else { "●" }.into());
        }
    });
    let weak = app.as_weak();
    app.on_copy_repositories(move || {
        use slint::Model;
        use std::io::Write;
        if let Some(app) = weak.upgrade() {
            let text = app.get_repositories().iter().map(|r| format!("{} | {} | {}\n{}", r.first, r.second, r.third, r.detail)).collect::<Vec<_>>().join("\n\n");
            let result = Command::new("wl-copy").stdin(std::process::Stdio::piped()).spawn().and_then(|mut child| { if let Some(mut input) = child.stdin.take() { input.write_all(text.as_bytes())?; } child.wait() });
            match result { Ok(status) if status.success() => { app.set_operation_status("Repository list copied".into()); app.set_status_kind(1); }, _ => { app.set_repo_copy(text.into()); app.set_operation_status("Clipboard helper unavailable — select and copy the list below".into()); app.set_status_kind(3); } }
        }
    });
    let cache = Arc::new(Mutex::new(Vec::<[String; 5]>::new()));
    let weak = app.as_weak();
    let cache_more = cache.clone();
    app.on_load_more(move || {
        if let Some(app) = weak.upgrade() {
            use slint::Model;
            let limit = app.get_results().row_count().saturating_add(500);
            display_results(&app, &cache_more.lock().unwrap(), limit);
        }
    });
    let weak = app.as_weak();
    let cache_sort = cache.clone();
    app.on_sort_packages(move |column| {
        let Some(app) = weak.upgrade() else { return; };
        if !(0..=4).contains(&column) || app.get_busy() || app.get_change_busy() || !app.get_packages_loaded() { return; }
        use slint::Model;
        let descending = if app.get_sort_column() == column { !app.get_sort_descending() } else { false };
        app.set_sort_column(column); app.set_sort_descending(descending);
        let limit = app.get_results().row_count().max(500);
        let mut rows = cache_sort.lock().unwrap();
        package_sort::sort(&mut rows, column, descending);
        // Clear the selected row if it moves out of the visible page.
        if !rows.iter().take(limit).any(|r| r[0] == app.get_selected_package().as_str() && r[1] == app.get_selected_version().as_str() && r[2] == app.get_selected_arch().as_str() && r[3] == app.get_selected_repo().as_str() && r[4] == app.get_selected_status().as_str()) {
            app.set_selected_package("".into()); app.set_selected_status("".into()); app.set_package_size("—".into()); app.set_package_summary("".into()); app.set_package_description("".into()); app.set_package_description_open(false); app.set_detail("".into());
        }
        display_results(&app, &rows, limit);
    });
    let weak = app.as_weak();
    app.on_load_admin(move |page, all| {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_admin_busy() { return; }
        app.set_admin_busy(true); app.set_repo_adding(false); app.set_repo_priority_edit(false);
        app.set_admin_status("Reading cached system data...".into());
        app.set_lock_selected("".into()); app.set_lock_label("".into()); app.set_lock_adding(false); app.set_lock_name("".into()); app.set_admin_detail("Select a row for details.".into()); app.set_admin_target("".into()); app.set_admin_value("".into());
        if page == 4 { app.set_repo_copy("".into()); app.set_repositories(ModelRc::default()); } else { app.set_locks(ModelRc::default()); }
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let result = admin_rows(page, all);
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_admin_busy(false);
                match result {
                    Ok(rows) => {
                        let count = rows.len();
                        let model = ModelRc::from(Rc::new(VecModel::from(rows.into_iter().map(|[first, second, third, detail]| AdminRow { enabled: third == "Enabled", first: first.into(), second: second.into(), third: third.into(), detail: detail.into() }).collect::<Vec<_>>())));
                        if page == 4 { app.set_repositories(model); } else { app.set_locks(model); }
                        app.set_admin_status(format!("{count} {}", if page == 4 { if count == 1 { "repository" } else { "repositories" } } else if count == 1 { "lock" } else { "locks" }).into());
                    }
                    Err(e) => app.set_admin_status(e.into()),
                }
            });
        });
    });
    if let Some(index) = config_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse::<i32>().ok()).filter(|i| (0..=3).contains(i)) {
        app.global::<Theme>().set_index(index);
    }
    app.on_theme_changed(|index| {
        if let Some(p) = config_path() {
            if let Err(e) = std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(&p, index.to_string())) { eprintln!("Cannot save theme: {e}"); }
        }
    });
    // One metadata worker; rapid clicks coalesce instead of starting a
    // Zypper process for every row. Only the current selection may update UI.
    let (size_tx, size_rx) = std::sync::mpsc::channel::<(u64, [String; 5])>();
    let selection_generation = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let worker_generation = selection_generation.clone();
    let weak = app.as_weak();
    std::thread::spawn(move || {
        while let Ok((mut generation, mut key)) = size_rx.recv() {
            while let Ok((next_generation, next)) = size_rx.recv_timeout(std::time::Duration::from_millis(120)) {
                generation = next_generation; key = next;
            }
            let details = package_size::lookup(&[key[0].clone(),key[1].clone(),key[2].clone(),key[3].clone()]);
            let actions = package_variant::lookup(&key);
            let current_generation = worker_generation.clone();
            let _ = weak.upgrade_in_event_loop(move |app| {
                if generation == current_generation.load(std::sync::atomic::Ordering::Relaxed) && !app.get_busy() && [app.get_selected_package(), app.get_selected_version(), app.get_selected_arch(), app.get_selected_repo(), app.get_selected_status()]
                    .iter().zip(&key).all(|(current, expected)| current.as_str() == expected.as_str())
                {
                    app.set_package_size(details.sizes.into());
                    app.set_package_summary(details.summary.into());
                    app.set_package_description(details.description.into());
                    app.set_variant_label(package_variant::label(&actions.mode).into());
                    app.set_variant_mode(actions.mode.into()); app.set_variant_target(actions.target.into());
                    app.set_variant_remove(actions.remove.into()); app.set_variant_note(actions.note.into());
                }
            });
        }
    });
    let weak = app.as_weak();
    app.on_inspect_package_size(move || {
        if let Some(app) = weak.upgrade() {
            app.set_package_size("Reading package details…".into());
            app.set_package_summary("Reading package description…".into());
            app.set_package_description("".into());
            app.set_package_description_open(false);
            app.set_variant_mode("".into()); app.set_variant_target("".into()); app.set_variant_label("".into());
            app.set_variant_remove("".into()); app.set_variant_note("".into());
            let generation = selection_generation.fetch_add(1, std::sync::atomic::Ordering::Relaxed).wrapping_add(1);
            if size_tx.send((generation, [app.get_selected_package(), app.get_selected_version(), app.get_selected_arch(), app.get_selected_repo(), app.get_selected_status()].map(|s| s.to_string()))).is_err() {
                app.set_package_size("Package size: Unknown".into());
                app.set_package_summary("No package description available.".into());
            }
        }
    });
    let weak = app.as_weak();
    app.on_search(move |query, filter| {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_busy() || app.get_change_busy() || app.get_lab_running() || app.get_review_open() { return; }
        let query = if query.trim().is_empty() { "*".to_owned() } else { query.trim().to_owned() };
        app.set_selected_package("".into()); app.set_selected_status("".into()); app.set_package_size("—".into()); app.set_package_summary("".into()); app.set_package_description("".into()); app.set_package_description_open(false);
        app.set_busy(true);
        app.set_packages_loaded(false);
        app.set_search_partial(false);
        app.set_has_more(false);
        cache.lock().unwrap().clear();
        app.set_search_status("Searching cached package data...".into());
        app.set_results(ModelRc::default());
        app.set_detail("Select a result to inspect its metadata.".into());
        let weak = app.as_weak();
        let cache = cache.clone();
        let (column, descending) = (app.get_sort_column(), app.get_sort_descending());
        std::thread::spawn(move || {
            let result = search(&query, filter).map(|(mut rows, partial)| {
                package_sort::sort(&mut rows, column, descending);
                (rows, partial)
            });
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_busy(false);
                match result {
                    Ok((rows, partial)) => {
                        app.set_search_partial(partial);
                        display_results(&app, &rows, 500);
                        *cache.lock().unwrap() = rows;
                    }
                    Err(e) => app.set_search_status(e.into()),
                }
            });
        });
    });
    let weak = app.as_weak();
    app.on_copy_output(move |output| {
        let Some(app) = weak.upgrade() else { return; };
        let output = output.to_string();
        let weak = app.as_weak();
        std::thread::spawn(move || {
            use std::io::Write;
            let clipboard = |cmd: &str, args: &[&str]| -> std::io::Result<bool> {
                let mut child = std::process::Command::new(cmd).args(args).stdin(std::process::Stdio::piped()).spawn()?;
                let written = child.stdin.take().unwrap().write_all(output.as_bytes());
                let status = child.wait()?;
                written?;
                Ok(status.success())
            };
            let copied = clipboard("wl-copy", &[]).unwrap_or(false) ||
                clipboard("xclip", &["-selection", "clipboard"]).unwrap_or(false);
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_output_copy_status(if copied { "Output copied".into() } else { "Clipboard unavailable — select text and press Ctrl+C.".into() });
            });
        });
    });
    let pending_key = Arc::new(Mutex::new(None::<rpm_inspect::KeyCandidate>));
    let pending = pending_key.clone(); let weak = app.as_weak();
    app.on_cancel_key(move || {
        if let Some(app) = weak.upgrade() {
            if app.get_rpm_busy() { return; }
            pending.lock().unwrap().take(); app.set_key_confirmed(false); app.set_key_review_open(false);
        }
    });
    let pending = pending_key.clone(); let weak = app.as_weak();
    app.on_choose_key(move || {
        let Some(app) = weak.upgrade() else { return; };
        if (app.get_rpm_busy() || app.get_change_busy() || app.get_session_busy() || app.get_busy() || app.get_admin_busy() || app.get_history_busy() || app.get_lab_running()) || app.get_review_open() || app.get_lab_open() || app.get_page() != 2 || app.get_rpm_signature().as_str() != "Signing key missing" { return; }
        let ids: Vec<String> = app.get_rpm_key_ids().split_whitespace().map(str::to_owned).collect();
        if ids.is_empty() { app.set_rpm_status("Signing key ID unavailable — see details.".into()); return; }
        pending.lock().unwrap().take();
        if !begin_file_dialog(&app) { return; }
        app.set_rpm_status("Inspecting public key…".into());
        let weak = app.as_weak(); let pending = pending.clone();
        std::thread::spawn(move || {
            let selection = rpm_inspect::choose_key_file();
            let _ = weak.clone().upgrade_in_event_loop(|app| restore_file_dialog(&app));
            let result = selection.and_then(|path| path.map(|p| rpm_inspect::inspect_key(&p)).transpose());
            let _ = weak.upgrade_in_event_loop(move |app| {
            app.set_rpm_busy(false);
            match result {
                Ok(Some(key)) if key.matches_missing(&ids) => {
                    app.set_key_identity(key.identity.clone().into()); app.set_key_fingerprint(key.fingerprints.join("\n").into());
                    app.set_key_source(key.source.clone().into()); app.set_key_confirmed(false); app.set_key_review_open(true);
                    *pending.lock().unwrap() = Some(key);
                    app.set_rpm_status("Review public key before importing.".into());
                }
                Ok(Some(key)) => app.set_rpm_status(format!("Wrong key. Required ID: {}. Selected primary fingerprint: {}. No key imported.", ids.join(", "), key.fingerprint).into()),
                Ok(None) => app.set_rpm_status("No key selected.".into()),
                Err(e) => { app.set_rpm_status(e.clone().into()); app.set_operation_status(e.into()); app.set_status_kind(3); }
            }
            });
        });
    });
    let pending = pending_key.clone(); let weak = app.as_weak();
    app.on_import_key(move || {
        let Some(app) = weak.upgrade() else { return; };
        if (app.get_rpm_busy() || app.get_change_busy() || app.get_session_busy() || app.get_busy() || app.get_admin_busy() || app.get_history_busy() || app.get_lab_running()) || !app.get_key_review_open() || !app.get_key_confirmed() || app.get_page() != 2 || !app.get_session_active() || app.get_rpm_signature().as_str() != "Signing key missing" { return; }
        let Some(key) = pending.lock().unwrap().take() else { return; };
        let path = PathBuf::from(app.get_rpm_path().as_str()); let digest = app.get_rpm_sha256().to_string();
        app.set_key_review_open(false); app.set_rpm_busy(true); app.set_rpm_status("Importing reviewed public key…".into());
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let result = (|| -> Result<(), String> {
            let before = rpm_inspect::recheck(&path, &digest)?;
            if before.signature != "Signing key missing" || !key.matches_missing(&before.key_ids) {
                return Err("RPM signing status changed. Review again before importing.".into());
            }
            match admin_session::request(&["import-public-key".into(), key.armor, key.fingerprint]) {
                Some(Ok((0, _, _))) => Ok(()),
                Some(Ok((_, out, err))) => Err(format!("Key import failed: {} {}", String::from_utf8_lossy(&out), String::from_utf8_lossy(&err))),
                Some(Err(e)) => Err(e),
                None => Err("Administrator session expired. Unlock and review the key again.".into()),
            } })();
            let rechecked = rpm_inspect::recheck(&path, &digest);
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_rpm_busy(false); app.set_session_active(admin_session::active());
                let imported = result.is_ok();
                let status = match result { Ok(()) => "Public key imported. RPM checked again.".to_owned(), Err(e) => e };
                match rechecked {
                    Ok(r) => show_rpm(&app, r, &status),
                    Err(e) => { app.invoke_clear_rpm(); app.set_rpm_status(format!("{status} {e}").into()); }
                }
                app.set_operation_status(status.into());
                app.set_status_kind(if imported && app.get_rpm_signature().as_str() == "Signature check passed" { 1 } else { 3 });
            });
        });
    });
    let weak = app.as_weak();
    app.on_recheck_rpm(move || {
        let Some(app) = weak.upgrade() else { return; };
        if (app.get_rpm_busy() || app.get_change_busy() || app.get_session_busy() || app.get_busy() || app.get_admin_busy() || app.get_history_busy() || app.get_lab_running()) || app.get_rpm_path().is_empty() || app.get_key_review_open() { return; }
        let path = PathBuf::from(app.get_rpm_path().as_str()); let digest = app.get_rpm_sha256().to_string();
        app.set_rpm_busy(true);
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let result = rpm_inspect::recheck(&path, &digest);
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_rpm_busy(false);
                match result {
                    Ok(r) => show_rpm(&app, r, "RPM checked again — no package changes made."),
                    Err(e) => { app.invoke_clear_rpm(); app.set_rpm_status(e.into()); }
                }
            });
        });
    });
    let pending = pending_key.clone(); let weak = app.as_weak();
    app.on_clear_rpm(move || {
        if let Some(app) = weak.upgrade() {
            pending.lock().unwrap().take(); app.set_key_confirmed(false); app.set_key_review_open(false); app.set_rpm_install_policy(0); app.set_rpm_integrity("Not checked".into()); app.set_rpm_key_ids("".into());
            app.set_rpm_sha256("".into()); app.set_rpm_path("".into()); app.set_rpm_name("No RPM selected".into());
            app.set_rpm_version("—".into()); app.set_rpm_arch("—".into()); app.set_rpm_size("—".into());
            app.set_rpm_signature("Not checked".into()); app.set_rpm_signature_details("".into()); app.set_rpm_details_open(false); app.set_rpm_compat("Not checked".into());
            app.set_rpm_installed("Not checked".into()); app.set_rpm_requires("".into());
            app.set_rpm_status("Choose a local RPM to inspect.".into());
        }
    });
    let weak = app.as_weak();
    app.on_choose_rpm(move || {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_rpm_busy() || app.get_key_review_open() { return; }
        if !begin_file_dialog(&app) { return; }
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let selection = rpm_inspect::choose();
            let _ = weak.clone().upgrade_in_event_loop(|app| restore_file_dialog(&app));
            let result = selection.and_then(|path| path.map(|p| rpm_inspect::inspect(&p)).transpose());
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_rpm_busy(false);
                match result {
                    Ok(Some(r)) => {
                        show_rpm(&app, r, "RPM inspected — no changes made");
                    }
                    Ok(None) => (),
                    Err(e) => { app.invoke_clear_rpm(); app.set_rpm_status(e.into()); }
                }
            });
        });
    });
    // The lab reserves an unlocked administrator session for allowlisted previews and experimental transactions.
    let lab = Rc::new(std::cell::RefCell::new(None::<(std::sync::mpsc::Sender<interactive::Reply>, std::sync::mpsc::Receiver<interactive::Event>)>));
    let weak = app.as_weak(); let slot = lab.clone();
    app.on_lab_start(move |mode, target| {
        let Some(app) = weak.upgrade() else { return; };
        if slot.borrow().is_some() || app.get_change_busy() || app.get_session_busy() || app.get_busy() || app.get_admin_busy() || app.get_rpm_busy() || app.get_history_busy() || app.get_review_open() { return; }
        let kind = mode.to_string();
        let plain = kind.strip_prefix("live-").unwrap_or(&kind);
        let variant = package_variant::MODES.contains(&plain);
        if variant && !selected_variant(&app, plain, target.as_str()) { return; }
        let real = (variant && kind.starts_with("live-")) || matches!(kind.as_str(), "live-install" | "live-remove" | "live-reinstall" | "live-verify" | "live-rpm" | "live-update");
        if real {
            if kind == "live-rpm" {
                if app.get_page() != 2 || app.get_rpm_path().as_str() != target.as_str() || app.get_rpm_sha256().len() != 64 || app.get_rpm_install_policy() == 0 || app.get_key_review_open() { return; }
            } else if kind == "live-update" {
                if app.get_page() != 0 || !target.is_empty() || changes::system_update_verb().is_none() { return; }
            } else if kind == "live-verify" {
                if app.get_page() != 3 || !target.is_empty() { return; }
            } else if variant {
                if !app.get_package_live_mode() { return; }
            } else if app.get_page() == 1 {
                return;
            } else if app.get_page() != 7 { return; }
        }
        let (mode, target, label) = if kind == "demo" {
            (kind.clone(), String::new(), "Simulation".to_owned())
        } else {
            let change = match changes::Changes::new(kind.strip_prefix("live-").unwrap_or(&kind), target.as_str()) { Ok(c) => c, Err(e) => { app.set_operation_status(e.into()); app.set_status_kind(3); return; } };
            let target = if variant { target.to_string() } else if (real && kind != "live-verify" && kind != "live-update") || matches!(kind.as_str(), "install" | "remove" | "reinstall" | "rpm") { change.args.last().cloned().unwrap_or_default() } else { String::new() };
            let mode = if kind == "update" { change.args[0].clone() } else if kind == "live-update" { format!("live-{}", change.args[0]) } else { kind.clone() };
            (mode, target, change.label)
        };
        if mode != "demo" && !admin_session::active() { app.set_session_active(false); app.set_operation_status("Unlock administrator before starting a preview.".into()); app.set_status_kind(3); return; }
        app.set_lab_log_available(false); app.set_lab_log_status("".into()); app.set_lab_progress(-1); app.set_lab_staged("".into()); app.set_lab_real(real); app.set_lab_committed(false); app.set_lab_kind(kind.into()); app.set_lab_target(target.clone().into()); app.set_lab_operation(label.into());
        let (etx, erx) = std::sync::mpsc::channel(); let (rtx, rrx) = std::sync::mpsc::channel();
        *slot.borrow_mut() = Some((rtx, erx));
        app.set_lab_details(false); app.set_lab_open(true); app.set_lab_running(true); app.set_lab_waiting(false); app.set_lab_demo(mode == "demo");
        app.set_lab_summary(ModelRc::new(VecModel::from(vec![slint::SharedString::default(); 5]))); app.set_lab_has_summary(false); app.set_lab_other_detail("".into()); app.set_lab_download("Unknown".into()); app.set_lab_category(0); app.set_lab_result(0);
        app.set_lab_title(if real { "Planning real transaction…" } else { "Starting interactive preview…" }.into()); app.set_lab_text(if real { "Experimental operation. Review all changes before approving." } else { "No package installation will be performed." }.into()); app.set_lab_log("".into()); app.set_lab_options(ModelRc::default()); app.set_lab_selected(-1);
        let worker_target = if mode == "live-rpm" { format!("{}\n{}{}", target, app.get_rpm_sha256(), if app.get_rpm_install_policy() == 2 { "\nallow-unverified" } else { "" }) } else { target };
        std::thread::spawn(move || interactive::run(mode, worker_target, etx, rrx));
    });
    let weak = app.as_weak(); let slot = lab.clone();
    app.on_lab_answer(move || {
        let Some(app) = weak.upgrade() else { return; };
        if !app.get_lab_waiting() { return; }
        let i = app.get_lab_selected();
        if i < 0 { return; }
        use slint::Model;
        let Some(option) = app.get_lab_options().row_data(i as usize) else { return; };
        if let Some((tx,_)) = slot.borrow().as_ref() {
            if tx.send(interactive::Reply::Answer(option.value.to_string())).is_ok() {
                if app.get_lab_real() && app.get_lab_title().as_str() == "Confirm planned changes" && option.value.as_str() == "y" { app.set_lab_committed(true); }
                app.set_lab_waiting(false); app.set_lab_selected(-1); app.set_lab_title("Waiting for next result…".into());
            }
        }
    });
    let weak = app.as_weak(); let slot = lab.clone();
    app.on_lab_stop(move || {
        if let Some(app) = weak.upgrade() {
            if app.get_lab_running() && app.get_lab_committed() { return; }
            if let Some((tx,_)) = slot.borrow().as_ref() { let _ = tx.send(interactive::Reply::Stop); app.set_lab_waiting(false); app.set_lab_title("Stopping preview…".into()); }
            else {
                app.set_lab_open(false);
                if app.get_lab_real() && app.get_page() == 1 && !app.get_packages_loaded() && !app.get_busy() { app.invoke_search(app.get_query(), app.get_package_filter()); }
            }
        }
    });
    let lab_timer = slint::Timer::default();
    let weak = app.as_weak(); let slot = lab.clone();
    lab_timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(100), move || {
        let Some(app) = weak.upgrade() else { return; };
        let mut finished = false;
        if let Some((_,rx)) = slot.borrow().as_ref() {
            for _ in 0..128 {
                match rx.try_recv() {
                    Ok(interactive::Event::Prompt(p)) => {
                        if app.get_lab_title().as_str() == "Stopping preview…" { continue; }
                        app.set_lab_progress(-1); app.set_lab_title(p.title.into()); app.set_lab_text(p.text.into()); app.set_lab_selected(-1);
                        let options = p.options.into_iter().map(|(value,label)| LabOption { value: value.into(), label: label.into() }).collect::<Vec<_>>();
                        app.set_lab_options(ModelRc::new(VecModel::from(options))); app.set_lab_waiting(true);
                    }
                    Ok(interactive::Event::Summary(rows, size)) => {
                        let updates = rows.iter().filter(|(k,_)| k == "Update").count();
                        let installs = rows.iter().filter(|(k,_)| k == "Install").count();
                        let removals = rows.iter().filter(|(k,_)| k == "Remove").count();
                        let other = rows.iter().filter(|(k,_)| !matches!(k.as_str(), "Update" | "Install" | "Remove")).map(|(_,name)| name).collect::<std::collections::BTreeSet<_>>().len();
                        let mut breakdown = std::collections::BTreeMap::<String, usize>::new();
                        for (kind, _) in &rows {
                            if !matches!(kind.as_str(), "Update" | "Install" | "Remove") { *breakdown.entry(kind.clone()).or_default() += 1; }
                        }
                        app.set_lab_other_detail(breakdown.into_iter().map(|(kind, count)| format!("{count} {kind}")).collect::<Vec<_>>().join(" · ").into());
                        app.set_lab_updates(updates.to_string().into()); app.set_lab_installs(installs.to_string().into()); app.set_lab_removals(removals.to_string().into()); app.set_lab_other(other.to_string().into());
                        let mut lists = vec![String::new(); 5];
                        let mut grouped = std::collections::BTreeMap::<String, Vec<String>>::new();
                        for (kind, name) in rows {
                            let index = match kind.as_str() { "Update" => 1, "Install" => 2, "Remove" => 3, _ => 4 };
                            if index != 4 {
                                lists[index].push_str(&format!("{kind}: {name}\n"));
                            } else {
                                let kinds = grouped.entry(name.clone()).or_default();
                                if !kinds.contains(&kind) { kinds.push(kind.clone()); }
                            }
                            let kinds = grouped.entry(format!("\0{name}")).or_default();
                            if !kinds.contains(&kind) { kinds.push(kind); }
                        }
                        for (name, kinds) in grouped {
                            if let Some(name) = name.strip_prefix('\0') {
                                lists[0].push_str(&format!("{}: {name}\n", kinds.join(" + ")));
                            } else {
                                lists[4].push_str(&format!("{}: {name}\n", kinds.join(" + ")));
                            }
                        }
                        app.set_lab_summary(ModelRc::new(VecModel::from(lists.into_iter().map(|s| -> slint::SharedString { if s.is_empty() { "No entries reported in this category.".into() } else { s.into() } }).collect::<Vec<_>>())));
                        app.set_lab_download(size.into()); app.set_lab_has_summary(true); app.set_lab_category(0);
                    }
                    Ok(interactive::Event::LogAvailable) => { app.set_lab_log_available(true); }
                    Ok(interactive::Event::Staged(info)) => { app.set_lab_staged(info.into()); }
                    Ok(interactive::Event::TransactionApproved) => {
                        app.set_lab_committed(true); app.set_lab_title("Applying changes — do not close".into()); app.set_lab_text("Zypper has been approved to perform real changes. Stop is disabled until it exits.".into());
                    }
                    Ok(interactive::Event::Progress(message, percent)) => { if !app.get_lab_waiting() { app.set_lab_progress(percent); if !message.is_empty() { app.set_lab_text(message.into()); } } }
                    Ok(interactive::Event::Log(line)) => {
                        let mut log = app.get_lab_log().to_string(); log.push_str(&line); log.push('\n');
                        if log.len() > 128 * 1024 { let mut cut = log.len() - 128 * 1024; while !log.is_char_boundary(cut) { cut += 1; } log.drain(..cut); }
                        app.set_lab_log(log.into());
                    }
                    Ok(interactive::Event::Finished(success, message)) => { let cancelled = (!app.get_lab_real() || !app.get_lab_committed()) && (message.contains("cancelled by user") || message.contains("declined")); let timeout = message.contains("Timed out") || message.contains("No output for");
                        app.set_lab_result(if cancelled { 2 } else if timeout { 3 } else if success { 1 } else { 4 });
                        let is_lab = app.get_page() == 7;
                        app.set_lab_title(match (is_lab, cancelled, timeout, success) {
                            (true, true, _, _) => "Test cancelled", (false, true, _, _) => "Preview cancelled",
                            (true, _, true, _) => "Test timed out", (false, _, true, _) => "Preview timed out",
                            (true, _, _, true) => "Test completed", (false, _, _, true) => "Preview completed",
                            (true, _, _, _) => "Test could not complete", _ => "Preview could not complete",
                        }.into()); if success && message.starts_with(interactive::NO_UPDATES_MESSAGE) { app.set_lab_title("No updates available".into()); app.set_lab_has_summary(false); } else if !success && message.starts_with(interactive::LOCKED_MESSAGE_PREFIX) { app.set_lab_title("Package manager is busy".into()); } else if app.get_lab_real() { app.set_lab_title(if cancelled { "Transaction cancelled" } else if success && message.contains("without final transaction approval") { "No approved package changes" } else if success { "Transaction completed" } else { "Transaction outcome requires review" }.into()); } let message = if !app.get_lab_demo() && !admin_session::active() { format!("{message}\nAdministrator session closed. Unlock again for another live test.") } else { message }; app.set_lab_text(message.into()); finished = true; break; }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => { app.set_lab_result(4); app.set_lab_title("Preview interrupted".into()); app.set_lab_text(if app.get_lab_real() { "Transaction worker disconnected. Check Package history and supervisor log before retrying." } else { "The test worker disconnected. No actual installation was requested." }.into()); finished = true; break; }
                }
            }
        }
        if finished { slot.borrow_mut().take(); app.set_session_active(admin_session::active()); app.set_lab_progress(-1); app.set_lab_running(false); app.set_lab_waiting(false); app.set_lab_selected(-1);
            if app.get_lab_real() {
                app.set_packages_loaded(false); app.set_selected_package("".into()); app.set_selected_status("".into()); app.set_package_size("—".into()); app.set_package_summary("".into()); app.set_package_description("".into()); app.set_package_description_open(false); app.set_results(ModelRc::default()); app.set_has_more(false); app.set_search_partial(false); app.set_overview_updates("Not checked".into()); app.invoke_refresh_overview();
                if app.get_page() == 1 && matches!(app.get_lab_result(), 1 | 2) { app.invoke_search(app.get_query(), app.get_package_filter()); }
                let weak = app.as_weak(); std::thread::spawn(move || { if reboot_needed() == Some(true) { let _ = weak.upgrade_in_event_loop(|app| app.set_restart_recommended(true)); } });
            }
        }
    });
    let pending = Rc::new(std::cell::RefCell::new(None::<changes::Changes>));
    let weak = app.as_weak(); let p = pending.clone();
    app.on_prepare(move |kind, target| {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_session_busy() || app.get_change_busy() || app.get_review_open() || app.get_busy() || app.get_rpm_busy() || app.get_admin_busy() || app.get_history_busy() { return; }
        if kind == "rpm" && (app.get_rpm_install_policy() == 0 || target != app.get_rpm_path()) { return; }
        if package_variant::MODES.contains(&kind.as_str()) && !selected_variant(&app, kind.as_str(), target.as_str()) { return; }
        let change = match changes::Changes::new(kind.as_str(), target.as_str()) { Ok(c) => c, Err(e) => { app.set_operation_status(e.into()); app.set_status_kind(2); return; } };
        *p.borrow_mut() = Some(change.clone());
        app.set_change_busy(true); app.set_review_open(true); app.set_review_ok(false); app.set_review_conflict(false);
        app.set_review_completed(false); app.set_review_package(if kind == "rpm" { format!("{} · RPM: {} · Installed: {}", app.get_rpm_name(), app.get_rpm_version(), app.get_rpm_installed()).into() } else { "".into() }); app.set_review_admin(false); app.set_show_details(false); app.set_technical(false); app.set_review_category(0); app.set_review_empty(false); app.set_review_license(false); app.set_review_warning(false); app.set_review_message("Checking planned changes…".into()); app.set_review_guidance("Zypper is checking the planned changes. No packages are being installed.".into()); app.set_review_command(change.command().into());
        app.set_review_title(change.label.clone().into()); app.set_review_action(if kind == "rpm" { "Review in Konsole".into() } else { change.action.clone().into() });
        set_review_summary(&app, ""); app.set_review_text("Checking planned changes…".into()); app.set_operation_status("Checking dependencies…".into()); app.set_status_kind(0);
        let weak = app.as_weak();
        std::thread::spawn(move || { let result = change.preview(); let _ = weak.upgrade_in_event_loop(move |app| {
            app.set_change_busy(false);
            match result {
                Ok((ok, text)) => {
                    let empty = ok && text.lines().any(|l| l.trim() == "Nothing to do.");
                    let license = !ok && text.contains("Aborting installation due to the need for license confirmation");
                    let conflict = !ok && !license && text.contains("Problem:") && text.contains("Solution");
                    if ok || license { set_review_summary(&app, &text); }
                    app.set_review_empty(empty); app.set_review_license(license); app.set_review_conflict(conflict);
                    app.set_review_warning(text.contains("excluded from file conflicts check"));
                    let (message, guidance) = if empty { match kind.as_str() {
                        "update" => ("Your system is up to date", "No package changes are required."),
                        "verify" => ("No package fixes required", "The dependency check completed successfully."),
                        "rpm" | "install" if text.contains("already installed") => ("Package already installed", "Zypper found no installation changes. See technical details for version information."),
                        _ => ("No changes required", "Zypper found nothing to do.")
                    }} else if license { app.set_review_action("Review licenses".into()); ("License agreement required", "Click Review licenses to continue in Konsole. Read the license and decide whether to accept it. No license is accepted automatically.") }
                    else if conflict { app.set_review_action("Review solutions".into()); ("Package conflicts require attention", "Click Review solutions to review the available choices in Konsole.") }
                    else if ok { ("Review planned changes", "Review the listed changes. Zypper will ask for final confirmation in Konsole.") }
                    else { ("Unable to check changes", "Open technical details to see the reason. Close this review and try again.") };
                    if kind == "update" { app.set_overview_updates(if empty { "Up to date".into() } else if ok || license { format!("{} upgrades (last check)", app.get_review_upgrades()).into() } else { "Check incomplete".into() }); }
                    app.set_review_message(message.into()); app.set_review_guidance(guidance.into()); app.set_review_text(text.into()); app.set_review_ok(ok && !empty); app.set_operation_status(message.into()); app.set_status_kind(if empty {1} else if ok {0} else if conflict || license {3} else {2});
                },
                Err(e) => { app.set_review_text(e.into()); app.set_review_message("Unable to check changes".into()); app.set_review_guidance("Open technical details for the reason.".into()); app.set_operation_status("Could not check changes".into()); app.set_status_kind(2); }
            }
        }); });
    });
    let weak = app.as_weak(); let p = pending.clone();
    app.on_admin_change(move |kind, target, value| {
        let Some(app) = weak.upgrade() else { return; };
        if (app.get_change_busy() || app.get_review_open()) || app.get_admin_busy() || app.get_busy() || app.get_rpm_busy() || app.get_history_busy() { return; }
        match changes::Changes::admin(kind.as_str(), target.as_str(), value.as_str()) {
            Ok(change) => {
                app.set_review_completed(false); app.set_review_package("".into()); app.set_review_empty(false); app.set_review_license(false); app.set_review_warning(false); app.set_review_conflict(false); app.set_review_ok(true); app.set_review_open(true);
                app.set_review_admin(true); app.set_show_details(false); app.set_review_command(change.command().into());
                app.set_review_title(change.label.clone().into()); app.set_review_action(change.action.clone().into());
                set_review_summary(&app, ""); app.set_review_text(format!("{}\n\n{}", change.label, if kind == "lock-remove" { "Only the selected lock will be removed. The package will not be removed." } else if kind == "lock-add" { "This lock protects the package from unwanted changes." } else { "Confirm this repository configuration change." }).into());
                app.set_operation_status("Review changes".into()); app.set_status_kind(0);
                *p.borrow_mut() = Some(change);
            }
            Err(e) => { app.set_operation_status(e.into()); app.set_status_kind(2); }
        }
    });
    let weak = app.as_weak(); let p = pending.clone();
    app.on_cancel_changes(move || { if let Some(app) = weak.upgrade() { if !app.get_change_busy() { p.borrow_mut().take(); app.set_review_open(false); app.set_review_ok(false); if !app.get_review_completed() && !app.get_review_empty() { app.set_operation_status("Ready".into()); app.set_status_kind(0); } } } });
    let weak = app.as_weak();
    app.on_apply_changes(move || {
        let Some(app) = weak.upgrade() else { return; };
        if app.get_change_busy() || (!app.get_review_ok() && !app.get_review_conflict() && !app.get_review_license()) || !app.get_review_open() { return; }
        let Some(change) = pending.borrow_mut().take() else { return; };
        app.set_review_ok(false); app.set_review_conflict(false); app.set_review_license(false); app.set_review_message("Waiting for Zypper…".into()); app.set_review_guidance(if app.get_review_admin() { "Applying the confirmed administrative change. Authentication may be requested." } else { "Complete the operation in Konsole." }.into()); app.set_change_busy(true); app.set_operation_status(if app.get_review_admin() { "Applying administrative change…" } else { "Waiting for Zypper in Konsole…" }.into()); app.set_status_kind(0);
        let weak = app.as_weak();
        std::thread::spawn(move || {
            let package_action = matches!(change.args.first().map(String::as_str), Some("dup" | "up" | "update" | "install" | "remove" | "verify"));
            let before = if package_action { rpm_snapshot() } else { None };
            let result = change.execute();
            let after = if package_action { rpm_snapshot() } else { None };
            let observed = before.as_ref().zip(after.as_ref()).map(|(a,b)| a != b);
            let driver_changed = before.as_ref().zip(after.as_ref()).map(|(a,b)| b.difference(a).any(|row| driver_or_kernel(row.split('\t').next().unwrap_or("")))).unwrap_or(false);
            let reboot = if package_action { reboot_needed() } else { None };
            let success = match change.action.as_str() { "Add lock" => "Package lock added", "Remove lock" => "Package lock removed", "Change priority" => "Repository priority updated", "Add repository" => "Repository added", "Remove repository" => "Repository removed", "Enable repository" => "Repository enabled", "Disable repository" => "Repository disabled", _ => "Zypper finished successfully" }; let _ = weak.upgrade_in_event_loop(move |app| {
            app.set_change_busy(false);
            set_review_summary(&app, "");
            match result {
                Ok(code) if code == 0 || (package_action && code == 102) => {
                    app.set_overview_updates("Not checked".into()); app.invoke_refresh_overview();
                    if package_action {
                        let changed = observed == Some(true);
                        let message = if changed { match change.action.as_str() { "Update system" => "System updated successfully", "Install" => "Installation completed", "Remove" => "Removal completed", _ => "System check completed" } } else if observed == Some(false) { "No package changes detected" } else { "Zypper completed — changes not verified" };
                        app.set_review_completed(true); app.set_review_admin(false); app.set_review_empty(false); app.set_review_warning(false); app.set_technical(false); app.set_show_details(false);
                        app.set_review_message(message.into());
                        app.set_review_guidance(if changed { "Zypper completed successfully and changes were detected in the RPM database. See Package history for individual changes." } else { "No completed package changes could be confirmed. Check package history if needed." }.into());
                        let restart = code == 102 || reboot == Some(true) || driver_changed;
                        if restart { app.set_restart_recommended(true); }
                        app.set_review_text(format!("Zypper exit status: {code}\nRPM database changed: {observed:?}\nZypper reboot check: {reboot:?}\nKernel/driver change detected: {driver_changed}\nFull terminal output is not captured.").into());
                        app.set_operation_status(if restart { "Operation completed — restart recommended" } else { message }.into()); app.set_status_kind(if restart || !changed {3} else {1});
                    } else {
                        app.set_review_open(false); if app.get_page() == 4 || app.get_page() == 5 { app.invoke_load_admin(app.get_page(), app.get_all_repos()); } app.set_operation_status(success.into()); app.set_status_kind(1);
                    }
                },
                Ok(code) => { app.set_review_text(format!("Zypper exited with status {code}. Check package history for any changes.").into()); app.set_review_message("Operation did not complete successfully".into()); app.set_review_guidance("Check technical details and package history before retrying.".into()); app.set_operation_status("Operation did not complete successfully".into()); app.set_status_kind(2); },
                Err(e) => { app.set_review_text(e.into()); app.set_review_message("Result unavailable".into()); app.set_review_guidance("Check technical details and package history.".into()); app.set_operation_status("Result unavailable".into()); app.set_status_kind(2); }
            }
            app.set_selected_package("".into()); app.set_selected_status("".into()); app.set_package_size("—".into()); app.set_package_summary("".into()); app.set_package_description("".into()); app.set_package_description_open(false); app.set_results(ModelRc::default()); app.set_packages_loaded(false); app.set_search_partial(false); app.set_has_more(false); app.set_detail("Search again to refresh package data.".into()); app.set_search_status("Search again to refresh package data.".into()); app.invoke_clear_rpm();
        }); });
    });
    let history = Arc::new(Mutex::new(Vec::<[String; 4]>::new()));
    let history_filter = history.clone();
    let weak = app.as_weak();
    app.on_filter_history(move |query| {
        if let Some(app) = weak.upgrade() { if !app.get_history_busy() { display_history(&app, &history_filter.lock().unwrap(), query.as_str()); } }
    });
    let weak = app.as_weak();
    app.on_read_history(move |privileged| {
        let Some(app) = weak.upgrade() else {return;};
        if app.get_session_busy() || app.get_history_busy() { return; }
        let history = history.clone(); history.lock().unwrap().clear();
        app.set_history_busy(true); app.set_history_text("Reading package history…".into());
        app.set_history_rows(ModelRc::default());
        let weak = app.as_weak(); std::thread::spawn(move || {
            let cached = if privileged { admin_session::request(&["history".into()]) } else { None };
            let result = match cached {
                Some(r) => r.map(|(code, out, err)| (code == 0, out, err)),
                None => {
                    let mut cmd = if privileged { let mut c = Command::new("/usr/bin/pkexec"); c.arg("/usr/bin/tail"); c } else { Command::new("/usr/bin/tail") };
                    cmd.args(["-n", "1000", "/var/log/zypp/history"]).output().map(|o| (o.status.success(), o.stdout, o.stderr)).map_err(|e| e.to_string())
                }
            };
            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_history_busy(false);
                match result {
                    Ok((true, out, _)) => {
                        let text = String::from_utf8_lossy(&out);
                        let rows = text.lines().rev().filter_map(|line| {
                            let f: Vec<_> = line.split('|').collect();
                            if f.len() < 4 || !matches!(f[1], "install" | "remove") { return None; }
                            Some([f[0].into(), format!("{} {}", f[2], f[3]), if f[1] == "install" { "Installed".into() } else { "Removed".into() }, line.into()])
                        }).collect::<Vec<_>>();
                        display_history(&app, &rows, app.get_history_query().as_str());
                        *history.lock().unwrap() = rows;
                    }
                    Ok((false, _, err)) => app.set_history_text(format!("Could not read history. Use Read as administrator if access is denied. {}", String::from_utf8_lossy(&err)).into()),
                    Err(e) => app.set_history_text(e.to_string().into()),
                }
            });
        });
    });
    if startup == 1 { app.invoke_search("".into(), 0); }
    // Keep the event loop alive while the file chooser is the only visible window.
    // Closing the main window explicitly still exits the application.
    app.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    });
    app.show()?;
    slint::run_event_loop_until_quit()?;
    app.hide()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn parse_search() {
        let xml = r#"<stream><search-result><solvable-list><solvable kind="package" name="Element" edition="1.0" arch="x86_64" repository="A &amp; B" status="installed"/></solvable-list></search-result></stream>"#;
        let r = parse(xml).unwrap(); assert_eq!(r[0][0], "Element"); assert_eq!(r[0][3], "A & B");
    }
    #[test] fn partial_search() {
        let xml = r#"<stream><search-result><solvable-list><solvable kind="package" name="plocate"/></solvable-list></search-result></stream>"#;
        let (rows, partial) = parse_search_result(106, xml, "").unwrap();
        assert!(partial); assert_eq!(rows[0][0], "plocate");
        assert!(parse_search_result(106, "<broken>", "").is_err());
        assert_eq!(parse_search_result(104, "", "").unwrap(), (vec![], false));
        assert!(parse_search_result(1, xml, "error").is_err());
    }
    #[test] fn invalid_xml() { assert!(parse("<broken>").is_err()); }
}
