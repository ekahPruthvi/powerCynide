use gtk4::gdk::{Display, Key};
use gtk4::glib::Propagation;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, EventControllerKey,
    EventControllerMotion, GestureClick, Label, Orientation, Overlay, PropagationPhase,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::process::{Command, exit};
use self_update::cargo_crate_version;

const BIN_PATH: &str = "/usr/bin/terminatee";
const REPO_OWNER: &str = "ekahPruthvi";
const REPO_NAME: &str = "powerCynide";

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
        _ => {}
    }

    let app = Application::builder()
        .application_id("org.scu.powercynide")
        .build();

    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &Application) {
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
