use gtk4::gdk::{Display, Key};
use gtk4::gio;
use gtk4::glib::variant::ToVariant;
use gtk4::glib::{self, Propagation, Variant};
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, EventControllerKey,
    EventControllerMotion, GestureClick, Label, Orientation, Overlay, PropagationPhase,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use self_update::cargo_crate_version;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio, exit};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const BIN_PATH: &str = "/usr/bin/terminatee";
const REPO_OWNER: &str = "ekahPruthvi";
const REPO_NAME: &str = "powerCynide";
const UPDATE_ACTION: &str = "powercynide-update";
const FIRST_CHECK_DELAY_SECS: u64 = 15;
const CHECK_INTERVAL_SECS: u64 = 60 * 60;

struct Program {
    name: &'static str,
    repo: &'static str,
    bin: &'static str,
    restart: bool,
}

const PROGRAMS: &[Program] = &[
    Program {
        name: "capsule",
        repo: "capsule_shell",
        bin: "/usr/bin/capsule",
        restart: true,
    },
    Program {
        name: "cos-ssd",
        repo: "cos-ssd",
        bin: "/usr/bin/cos-ssd",
        restart: true,
    },
    Program {
        name: "waul",
        repo: "Waul",
        bin: "/usr/bin/waul",
        restart: true,
    },
    Program {
        name: "altdock",
        repo: "altdock",
        bin: "/usr/bin/altdock",
        restart: true,
    },
    Program {
        name: "altDot",
        repo: "altDotlauncher",
        bin: "/usr/bin/altDot",
        restart: true,
    },
    Program {
        name: "calibrate",
        repo: "calibrate",
        bin: "/usr/bin/calibrate",
        restart: false,
    },
    Program {
        name: "octobacillus",
        repo: "octobacillus",
        bin: "/usr/bin/octobacillus",
        restart: false,
    },
    Program {
        name: "terminatee",
        repo: "powerCynide",
        bin: "/usr/bin/terminatee",
        restart: false,
    },
];

struct AvailableUpdate {
    program: &'static Program,
    current: String,
    latest: String,
}

struct UpdateOutcome {
    updated: bool,
    version: String,
}

fn ensure_writable(path: &str) -> Result<(), String> {
    use std::ffi::CString;

    let c_path = CString::new(path).map_err(|e| e.to_string())?;
    let path_obj = std::path::Path::new(path);

    if path_obj.exists() {
        let writable = unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 };
        if !writable {
            return Err(format!(
                "no write permission for '{}'. Try: sudo terminatee --update",
                path
            ));
        }
    }

    if let Some(parent) = path_obj.parent() {
        let c_parent =
            CString::new(parent.to_string_lossy().to_string()).map_err(|e| e.to_string())?;
        let dir_writable = unsafe { libc::access(c_parent.as_ptr(), libc::W_OK) == 0 };
        if !dir_writable {
            return Err(format!(
                "no write permission for directory '{}'. Try: sudo terminatee --update",
                parent.display()
            ));
        }
    }

    Ok(())
}

fn check_for_updates() -> Result<UpdateOutcome, Box<dyn std::error::Error>> {
    let status = self_update::backends::github::Update::configure()
        .repo_owner(REPO_OWNER)
        .repo_name(REPO_NAME)
        .bin_name("terminatee")
        .target("x86_64")
        .bin_install_path(BIN_PATH)
        .show_download_progress(true)
        .no_confirm(true)
        .current_version(cargo_crate_version!())
        .build()?
        .update()?;

    Ok(UpdateOutcome {
        updated: status.is_updated(),
        version: status.version().to_string(),
    })
}

fn run_update() -> i32 {
    println!("Checking for updates...");

    if let Err(msg) = ensure_writable(BIN_PATH) {
        eprintln!("Cannot update terminatee: {}", msg);
        return 1;
    }

    match check_for_updates() {
        Ok(o) if o.updated => {
            println!("terminatee updated to version {}", o.version);
            0
        }
        Ok(o) => {
            println!("terminatee is already up to date ({})", o.version);
            0
        }
        Err(e) => {
            eprintln!("Update failed: {}", e);
            1
        }
    }
}

fn installed_version(bin: &str) -> Option<String> {
    let out = Command::new(bin).arg("--version").output().ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout.lines().next()?.trim();
    let version = line.split_whitespace().last()?.trim();
    if version.is_empty() {
        None
    } else {
        Some(version.trim_start_matches('v').to_string())
    }
}

fn latest_release_version(repo: &str) -> Option<String> {
    let releases = self_update::backends::github::ReleaseList::configure()
        .repo_owner(REPO_OWNER)
        .repo_name(repo)
        .build()
        .ok()?
        .fetch()
        .ok()?;
    releases.latest().map(|r| r.version().to_string())
}

fn check_all_updates() -> Vec<AvailableUpdate> {
    let mut updates = Vec::new();

    for program in PROGRAMS {
        let current = match installed_version(program.bin) {
            Some(v) => v,
            None if program.name == "terminatee" => env!("CARGO_PKG_VERSION").to_string(),
            None => continue,
        };
        let Some(latest) = latest_release_version(program.repo) else {
            continue;
        };
        let newer = self_update::version::bump_is_greater(&current, &latest).unwrap_or(false);
        if newer {
            updates.push(AvailableUpdate {
                program,
                current,
                latest,
            });
        }
    }

    updates
}

fn send_update_notification(updates: &[AvailableUpdate]) -> Result<(), String> {
    let conn = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>)
        .map_err(|e| e.to_string())?;
    let body = updates
        .iter()
        .map(|u| format!("{}: {} -> {}", u.program.name, u.current, u.latest))
        .collect::<Vec<_>>()
        .join("\n");
    let actions: Vec<String> = vec![UPDATE_ACTION.to_string(), "Update now".to_string()];
    let hints: HashMap<String, Variant> = HashMap::new();
    let params = (
        "powerCynide",
        0u32,
        "software-update",
        "Updates available",
        body,
        actions,
        hints,
        -1i32,
    )
        .to_variant();

    conn.call_sync(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        None::<&gio::Cancellable>,
    )
    .map_err(|e| e.to_string())?;

    Ok(())
}

fn can_write_binary(path: &str) -> bool {
    use std::ffi::CString;

    let check = |p: &str| {
        CString::new(p)
            .map(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 })
            .unwrap_or(false)
    };

    let path_obj = Path::new(path);
    let file_ok = !path_obj.exists() || check(path);
    let dir_ok = path_obj
        .parent()
        .map(|d| check(&d.to_string_lossy()))
        .unwrap_or(true);

    file_ok && dir_ok
}

fn update_program(program: &Program) -> Result<(), String> {
    if program.name == "terminatee" && !Path::new(program.bin).exists() {
        return if run_update() == 0 {
            Ok(())
        } else {
            Err("self-update failed".to_string())
        };
    }

    let output = if can_write_binary(program.bin) {
        Command::new(program.bin).arg("--update").output()
    } else {
        Command::new("pkexec")
            .arg(program.bin)
            .arg("--update")
            .output()
    }
    .map_err(|e| e.to_string())?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let msg = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("exit status {}", output.status)
        };
        Err(msg)
    }
}

fn restart_program(name: &str, bin: &str) {
    let _ = Command::new("pkill").args(["-x", name]).status();
    thread::sleep(Duration::from_millis(300));
    match Command::new("setsid")
        .arg("-f")
        .arg(bin)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(_) => eprintln!("[powerCynide] restarted {}", name),
        Err(e) => eprintln!("[powerCynide] failed to restart {}: {}", name, e),
    }
}

fn apply_updates() {
    let updates = check_all_updates();
    if updates.is_empty() {
        return;
    }

    let mut updated: Vec<&'static str> = Vec::new();
    for update in &updates {
        match update_program(update.program) {
            Ok(()) => {
                eprintln!("[powerCynide] updated {}", update.program.name);
                updated.push(update.program.name);
            }
            Err(e) => {
                eprintln!(
                    "[powerCynide] failed to update {}: {}",
                    update.program.name, e
                );
            }
        }
    }

    let waul_updated = updated.contains(&"waul");
    if waul_updated {
        restart_program("waul", "/usr/bin/waul");
        restart_program("capsule", "/usr/bin/capsule");
    }

    for name in &updated {
        if waul_updated && (*name == "waul" || *name == "capsule") {
            continue;
        }
        if let Some(program) = PROGRAMS.iter().find(|p| p.name == *name) {
            if program.restart {
                restart_program(program.name, program.bin);
            }
        }
    }
}

fn spawn_action_listener(updating: Arc<AtomicBool>, last_signature: Arc<Mutex<Option<String>>>) {
    thread::spawn(move || {
        let ctx = glib::MainContext::new();
        let main_loop = glib::MainLoop::new(Some(&ctx), false);

        let result = ctx.with_thread_default(|| -> Result<(), String> {
            let conn = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>)
                .map_err(|e| e.to_string())?;
            let updating_cb = Arc::clone(&updating);
            let last_signature_cb = Arc::clone(&last_signature);

            conn.signal_subscribe(
                None,
                Some("org.freedesktop.Notifications"),
                Some("ActionInvoked"),
                Some("/org/freedesktop/Notifications"),
                None,
                gio::DBusSignalFlags::NONE,
                move |_conn, _sender, _path, _iface, _signal, params| {
                    let Some((_id, key)) = params.get::<(u32, String)>() else {
                        return;
                    };
                    if key != UPDATE_ACTION {
                        return;
                    }
                    if updating_cb.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    let updating = Arc::clone(&updating_cb);
                    let last_signature = Arc::clone(&last_signature_cb);
                    thread::spawn(move || {
                        apply_updates();
                        *last_signature.lock().unwrap() = None;
                        updating.store(false, Ordering::SeqCst);
                    });
                },
            );

            main_loop.run();
            Ok(())
        });

        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => eprintln!("[powerCynide] action listener failed: {}", e),
            Err(e) => eprintln!("[powerCynide] action listener context failed: {}", e),
        }
    });
}

fn spawn_signal_listener() {
    thread::spawn(|| {
        let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
        unsafe {
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, libc::SIGUSR1);
        }

        loop {
            let mut sig: libc::c_int = 0;
            if unsafe { libc::sigwait(&set, &mut sig) } != 0 {
                continue;
            }
            if sig != libc::SIGUSR1 {
                continue;
            }
            let exe =
                std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from(BIN_PATH));
            match Command::new(exe)
                .arg("--menu")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(_) => {}
                Err(e) => eprintln!("[powerCynide] failed to open menu: {}", e),
            }
        }
    });
}

fn run_daemon() -> ! {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGUSR1);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }

    let updating = Arc::new(AtomicBool::new(false));
    let last_signature: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    spawn_signal_listener();
    spawn_action_listener(updating, Arc::clone(&last_signature));
    thread::sleep(Duration::from_secs(FIRST_CHECK_DELAY_SECS));

    loop {
        let updates = check_all_updates();
        if updates.is_empty() {
            *last_signature.lock().unwrap() = None;
        } else {
            let signature = updates
                .iter()
                .map(|u| format!("{}:{}:{}", u.program.name, u.current, u.latest))
                .collect::<Vec<_>>()
                .join(",");
            let should_notify = {
                let mut last = last_signature.lock().unwrap();
                if last.as_deref() == Some(signature.as_str()) {
                    false
                } else {
                    *last = Some(signature);
                    true
                }
            };
            if should_notify {
                if let Err(e) = send_update_notification(&updates) {
                    eprintln!("[powerCynide] failed to send notification: {}", e);
                    *last_signature.lock().unwrap() = None;
                }
            }
        }
        thread::sleep(Duration::from_secs(CHECK_INTERVAL_SECS));
    }
}

const CSS: &str = "
    window { background: transparent; }
    .backdrop { background-color: rgba(0, 0, 0, 0.35); }

    .dialog {
        background: #c0c0c0;
        padding: 4px;
        border: 2px solid;
        border-color: #dfdfdf #000000 #000000 #dfdfdf;
        box-shadow: inset 1px 1px #ffffff, inset -1px -1px #808080,
                    0 12px 40px rgba(0, 0, 0, 0.45);
        font-family: 'Terminus', 'DejaVu Sans Mono', monospace;
        color: #000000;
    }

    .titlebar { background: #000080; padding: 5px 6px 5px 20px; }
    .title { color: #ffffff; font-size: 17px; font-weight: bold; }
    .message { font-size: 16px; }
    .buttons { padding: 0 20px 30px 20px; }

    button.action, button.x {
        all: unset;
        background: #c0c0c0;
        color: #000000;
        border: 2px solid;
        border-color: #ffffff #000000 #000000 #ffffff;
        box-shadow: inset -1px -1px #808080, inset 1px 1px #dfdfdf;
    }
    button.action { min-width: 90px; padding: 8px 6px; font-size: 16px; }
    button.x { min-width: 24px; min-height: 22px; font-weight: bold; }

    button.action:focus {
        outline: 1px dashed #000000;
        outline-offset: -6px;
        font-weight: bold;
        box-shadow: 0 0 0 1px #000000, inset -1px -1px #808080, inset 1px 1px #dfdfdf;
    }

    button.action:active, button.x:active {
        border-color: #000000 #ffffff #ffffff #000000;
        box-shadow: inset 1px 1px #808080;
    }
";

fn main() {
    let args: Vec<String> = std::env::args().collect();

    match args.get(1).map(String::as_str) {
        Some("--version") | Some("-V") => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            exit(0);
        }
        Some("--update") | Some("-U") => exit(run_update()),
        Some("--menu") | Some("-M") => run_menu(),
        Some("--help") | Some("-H") => {
            println!("usage: terminatee [option]");
            println!("  -V, --version        print version");
            println!("  -U, --update         self-update");
            println!("  -M, --menu           open the power menu");
            println!("  (no option)          run update checker in the background");
            exit(0);
        }
        Some(other) => {
            eprintln!("terminatee: unknown option '{}'", other);
            exit(2);
        }
        None => run_daemon(),
    }
}

fn run_menu() {
    // pkill -USR1 terminatee must not kill the open menu window
    unsafe {
        libc::signal(libc::SIGUSR1, libc::SIG_IGN);
    }

    let app = Application::builder()
        .application_id("org.scu.powercynide")
        .build();
    let window: Rc<RefCell<Option<ApplicationWindow>>> = Rc::new(RefCell::new(None));
    let window_ref = Rc::clone(&window);

    app.connect_activate(move |app| {
        if let Some(existing) = window_ref.borrow().as_ref() {
            existing.present();
            return;
        }
        let created = build_ui(app);
        *window_ref.borrow_mut() = Some(created);
    });
    // Do not let GApplication parse our own options like --menu
    let _ = app.run_with_args(&["terminatee"]);
}

fn build_ui(app: &Application) -> ApplicationWindow {
    // One fullscreen layer surface: dimmed backdrop + dialog on top
    let window = ApplicationWindow::new(app);
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_namespace(Some("powerCynage"));
    // Needed so the layer surface receives Esc / arrows / Enter
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    // -1 = cover panels/bars too
    window.set_exclusive_zone(-1);
    for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        window.set_anchor(edge, true);
    }

    let css = CssProvider::new();
    css.load_from_data(CSS);
    gtk4::style_context_add_provider_for_display(
        &Display::default().unwrap(),
        &css,
        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    // Background layer: clicking it exits
    let backdrop = GtkBox::new(Orientation::Vertical, 0);
    backdrop.set_css_classes(&["backdrop"]);
    backdrop.set_hexpand(true);
    backdrop.set_vexpand(true);
    let click = GestureClick::new();
    click.set_button(0); // any mouse button
    click.connect_released(|_, _, _, _| exit(0));
    backdrop.add_controller(click);

    // Title bar
    let title = Label::new(Some("System power menu"));
    title.set_css_classes(&["title"]);
    title.set_hexpand(true);
    title.set_halign(Align::Start);

    let x_btn = Button::with_label("✕");
    x_btn.set_css_classes(&["x"]);
    x_btn.set_valign(Align::Center);
    x_btn.set_focusable(false);
    x_btn.connect_clicked(|_| exit(0));

    let titlebar = GtkBox::new(Orientation::Horizontal, 8);
    titlebar.set_css_classes(&["titlebar"]);
    titlebar.append(&title);
    titlebar.append(&x_btn);

    // Message
    let message = Label::new(Some("What do you want to do?"));
    message.set_css_classes(&["message"]);
    message.set_vexpand(true);

    // Buttons
    let row = GtkBox::new(Orientation::Horizontal, 14);
    row.set_css_classes(&["buttons"]);
    row.set_halign(Align::Center);

    let actions: [(&str, fn()); 3] = [
        ("Shutdown", shutdown_computer),
        ("Restart", restart_computer),
        ("Logout", logout_session),
    ];

    let buttons: Vec<Button> = actions
        .into_iter()
        .map(|(name, action)| {
            let button = Button::with_label(name);
            button.set_css_classes(&["action"]);
            button.connect_clicked(move |_| action());

            // Hovering moves the selection, so only one button is ever highlighted
            let hover = EventControllerMotion::new();
            let target = button.clone();
            hover.connect_enter(move |_, _, _| {
                target.grab_focus();
            });
            button.add_controller(hover);

            row.append(&button);
            button
        })
        .collect();

    let dialog = GtkBox::new(Orientation::Vertical, 0);
    dialog.set_css_classes(&["dialog"]);
    dialog.set_halign(Align::Center);
    dialog.set_valign(Align::Center);
    dialog.set_size_request(480, 170);
    dialog.append(&titlebar);
    dialog.append(&message);
    dialog.append(&row);

    let overlay = Overlay::new();
    overlay.set_child(Some(&backdrop));
    overlay.add_overlay(&dialog);
    window.set_child(Some(&overlay));

    // Keyboard: Esc exits, arrows select, Enter runs
    let keys = EventControllerKey::new();
    keys.set_propagation_phase(PropagationPhase::Capture);
    let list = buttons.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        let current = list
            .iter()
            .position(|b| b.is_focus())
            .unwrap_or(list.len() - 1);
        match key {
            Key::Escape => exit(0),
            Key::Left | Key::Up => {
                list[(current + list.len() - 1) % list.len()].grab_focus();
            }
            Key::Right | Key::Down => {
                list[(current + 1) % list.len()].grab_focus();
            }
            Key::Return | Key::KP_Enter => list[current].emit_clicked(),
            _ => return Propagation::Proceed,
        }
        Propagation::Stop
    });
    window.add_controller(keys);

    window.present();
    // Start on Cancel so a stray Enter does nothing destructive
    buttons[buttons.len() - 1].grab_focus();
    window
}

fn run_action(program: &str, args: &[&str]) {
    let _ = Command::new("pamixer")
        .args(["--set-volume", "80"])
        .status();
    match Command::new(program).args(args).spawn() {
        Ok(_) => exit(0),
        Err(e) => eprintln!("Failed to run {program}: {e}"),
    }
}

fn shutdown_computer() {
    run_action("systemctl", &["poweroff"]);
}

fn restart_computer() {
    run_action("systemctl", &["reboot"]);
}

fn logout_session() {
    run_action("cyri", &["msg", "action", "quit", "-s"]);
}
