use barepad_core::{request, service};
use gtk4::{
    self as gtk,
    Orientation::{Horizontal, Vertical},
    glib,
    prelude::*,
};
use serde_json::Value;

fn button(
    title: &str,
    msg: &gtk::Label,
    f: impl Fn() -> anyhow::Result<()> + 'static,
) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    let msg = msg.clone();
    b.connect_clicked(move |_| {
        msg.set_text(&f().err().map(|e| format!("{e:#}")).unwrap_or_default())
    });
    b
}
fn label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.)
        .wrap(true)
        .selectable(true)
        .build()
}
fn panel() -> gtk::Box {
    let b = gtk::Box::new(Vertical, 12);
    b.set_margin_top(16);
    b.set_margin_bottom(16);
    b.set_margin_start(16);
    b.set_margin_end(16);
    b
}
fn clear(b: &gtk::Box) {
    while let Some(w) = b.first_child() {
        b.remove(&w)
    }
}
fn setting_window(parent: &gtk::Window) -> anyhow::Result<()> {
    let cfg = request(&["config", "get"])?;
    let w = gtk::Window::builder()
        .title("Settings")
        .transient_for(parent)
        .modal(true)
        .build();
    let b = panel();
    let msg = label("");
    for (key, title, choices) in [
        ("backend", "Input backend", &["auto", "native", "mouse"][..]),
        ("pointer", "Mouse counts per mm", &[]),
        ("scroll", "Scroll steps per mm", &[]),
        ("natural", "Natural scrolling (mouse)", &["true", "false"]),
        ("threshold_mm", "Movement threshold (mm)", &[]),
        ("tap_ms", "Tap duration (ms)", &[]),
        ("double_ms", "Drag interval (ms)", &[]),
        ("bind", "Local interface IP", &[]),
        ("port", "TCP port", &[]),
    ] {
        let row = gtk::Box::new(Horizontal, 8);
        let l = label(title);
        l.set_hexpand(true);
        row.append(&l);
        let value = cfg[key]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| cfg[key].to_string());
        let read: Box<dyn Fn() -> String> = if choices.is_empty() {
            let entry = gtk::Entry::builder().text(&value).width_chars(12).build();
            row.append(&entry);
            Box::new(move || entry.text().to_string())
        } else {
            let combo = gtk::ComboBoxText::new();
            for item in choices {
                combo.append(Some(item), item)
            }
            combo.set_active_id(Some(&value));
            row.append(&combo);
            Box::new(move || combo.active_id().unwrap().to_string())
        };
        let notice = msg.clone();
        let apply = gtk::Button::with_label("Apply");
        apply.connect_clicked(move |_| {
            notice.set_text(&match request(&["config", "set", key, &read()]) {
                Ok(v) if v["restart_required"] == true => {
                    "Saved. Restart the server for network changes.".into()
                }
                Ok(_) => "Saved.".into(),
                Err(e) => e.to_string(),
            })
        });
        row.append(&apply);
        b.append(&row)
    }
    b.append(&label("Applying a setting disconnects the active phone.\nUse desktop touchpad settings in native mode."));
    b.append(&msg);
    w.set_child(Some(&b));
    w.present();
    Ok(())
}
fn pair(b: &gtk::Box) -> anyhow::Result<()> {
    let raw = request(&["pair"])?;
    let code = qrcode::QrCode::new(raw.as_str().unwrap().as_bytes())?;
    let n = code.width();
    let bits = code.to_colors();
    let area = gtk::DrawingArea::new();
    area.set_content_width(360);
    area.set_content_height(360);
    area.set_draw_func(move |_, ctx, w, h| {
        let step = (w.min(h) as usize / (n + 8)).max(1) as f64;
        ctx.set_source_rgb(1., 1., 1.);
        let _ = ctx.paint();
        ctx.set_source_rgb(0., 0., 0.);
        let x = ((w as f64 - step * n as f64) / 2.).floor();
        let y = ((h as f64 - step * n as f64) / 2.).floor();
        for (i, c) in bits.iter().enumerate() {
            if *c == qrcode::Color::Dark {
                ctx.rectangle(
                    x + (i % n) as f64 * step,
                    y + (i / n) as f64 * step,
                    step,
                    step,
                )
            }
        }
        let _ = ctx.fill();
    });
    clear(b);
    b.append(&label(
        "Scan within two minutes, then verify the device ID.",
    ));
    b.append(&area);
    let cancel = gtk::Button::with_label("Cancel pairing");
    cancel.connect_clicked(|_| {
        let _ = request(&["cancel-pair"]);
    });
    b.append(&cancel);
    Ok(())
}
fn ui(app: &gtk::Application) {
    let w = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Barepad")
        .default_width(490)
        .default_height(560)
        .build();
    let b = panel();
    let msg = label("");
    let summary = label("Checking server…");
    b.append(&summary);
    let bar = gtk::Box::new(Horizontal, 6);
    for (name, action) in [("Start", "start"), ("Stop", "stop"), ("Restart", "restart")] {
        bar.append(&button(name, &msg, move || service(action)))
    }
    let auto = gtk::CheckButton::with_label("Start at login");
    auto.set_active(
        std::process::Command::new("systemctl")
            .args(["--user", "is-enabled", "--quiet", "barepadd.service"])
            .status()
            .is_ok_and(|s| s.success()),
    );
    let err = msg.clone();
    auto.connect_toggled(move |c| {
        if let Err(e) = service(if c.is_active() { "enable" } else { "disable" }) {
            err.set_text(&e.to_string())
        }
    });
    bar.append(&auto);
    b.append(&bar);
    let devices = gtk::Box::new(Vertical, 8);
    b.append(&devices);
    let actions = gtk::Box::new(Horizontal, 6);
    let qr = gtk::Box::new(Vertical, 6);
    let q = qr.clone();
    actions.append(&button("Pair new device", &msg, move || pair(&q)));
    let parent = w.downgrade();
    actions.append(&button("Settings", &msg, move || {
        setting_window(parent.upgrade().unwrap().upcast_ref())
    }));
    let parent = w.downgrade();
    actions.append(&button("Diagnostics", &msg, move || {
        let text = serde_json::to_string_pretty(&request(&["doctor"])?)?;
        let d = gtk::Window::builder()
            .title("Diagnostics")
            .transient_for(&parent.upgrade().unwrap())
            .default_height(400)
            .default_width(470)
            .build();
        let body = panel();
        let l = label(&text);
        let copy = gtk::Button::with_label("Copy diagnostics");
        copy.connect_clicked(move |btn| btn.clipboard().set_text(&text));
        body.append(&copy);
        body.append(
            &gtk::ScrolledWindow::builder()
                .vexpand(true)
                .child(&l)
                .build(),
        );
        d.set_child(Some(&body));
        d.present();
        Ok(())
    }));
    b.append(&actions);
    b.append(&msg);
    b.append(&qr);
    w.set_child(Some(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&b)
            .build(),
    ));
    w.present();
    let weak = w.downgrade();
    let mut old = Value::Null;
    glib::timeout_add_local(std::time::Duration::from_millis(750), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let Ok(v) = request(&["status"]) else {
            summary.set_text("Server unavailable");
            old = Value::Null;
            clear(&devices);
            clear(&qr);
            return glib::ControlFlow::Continue;
        };
        let c = &v["connected"];
        let address = v["addresses"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .take(3)
            .collect::<Vec<_>>()
            .join(", ");
        let backend = c["backend"]
            .as_str()
            .or(v["config"]["backend"].as_str())
            .unwrap();
        let connected = if let Some(name) = c["name"].as_str() {
            format!(
                "{}   {}",
                name,
                c["rtt_ms"]
                    .as_f64()
                    .map(|t| format!("{t:.2} ms RTT"))
                    .unwrap_or_default()
            )
        } else {
            "No connected device".into()
        };
        summary.set_text(&format!(
            "Server running   ·   {}   ·   {}\n{}   (port {})\n\n{}",
            v["session"].as_str().unwrap(),
            backend,
            address,
            v["port"],
            connected
        ));
        if v["pairing"] != true {
            clear(&qr)
        }
        let current = serde_json::json!([v["trusted"], v["pending"], c["id"]]);
        if old != current {
            clear(&devices);
            old = current;
            if let Some(id) = c["id"].as_str() {
                let id = id.to_owned();
                devices.append(&button("Disconnect", &msg, move || {
                    request(&["disconnect", &id])?;
                    Ok(())
                }))
            }
            if let Some(id) = v["pending"]["id"].as_str() {
                let id = id.to_owned();
                devices.append(&label(&format!(
                    "Pair {}?\n{}",
                    v["pending"]["name"].as_str().unwrap(),
                    id
                )));
                devices.append(&button("Approve", &msg, move || {
                    request(&["approve", &id])?;
                    Ok(())
                }))
            }
            devices.append(&label("Trusted devices"));
            let trusted = v["trusted"].as_object().unwrap();
            if trusted.is_empty() {
                devices.append(&label("None"))
            }
            for (id, name) in trusted {
                let row = gtk::Box::new(Horizontal, 8);
                let l = label(&format!("{}  ·  {}", name.as_str().unwrap(), &id[..12]));
                l.set_tooltip_text(Some(id));
                l.set_hexpand(true);
                row.append(&l);
                let id = id.clone();
                row.append(&button("Forget", &msg, move || {
                    request(&["forget", &id])?;
                    Ok(())
                }));
                devices.append(&row)
            }
        }
        glib::ControlFlow::Continue
    });
}
fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.barepad.Barepad")
        .build();
    app.connect_activate(ui);
    app.run()
}
