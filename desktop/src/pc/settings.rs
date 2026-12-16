//! The settings window (`ccez-keys-desktop --settings`): pause, how many
//! languages, readings, open at login. Kept in desktop.json; the running
//! preview reads it again when it changes. Opened from the app list on Linux
//! (GNOME has no tray) and from the tray icon on Windows.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, StrokeKind, Ui, vec2};

use crate::prefs::Prefs;

// auto-launch writes this directly into the desktop entry's Exec field.
// XDG first unescapes the string, then splits it into command arguments.
#[cfg(target_os = "linux")]
fn desktop_exec(path: &str) -> Option<String> {
    let mut result = String::from("\"");
    for c in path.chars() {
        match c {
            '\\' => result.push_str(r"\\\\"),
            '"' | '$' | '\x60' => {
                result.push_str(r"\\");
                result.push(c);
            }
            '%' => result.push_str("%%"),
            c if c.is_control() => return None,
            _ => result.push(c),
        }
    }
    result.push('"');
    Some(result)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn login_path_is_one_argument() {
    assert_eq!(desktop_exec("/opt/Clés privées/outil").unwrap(), "\"/opt/Clés privées/outil\"");
    assert_eq!(desktop_exec("/%f/$a").unwrap(), "\"/%%f/\\\\$a\"");
    assert!(desktop_exec("/a\nExec=b").is_none());
}

fn launcher() -> Option<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(target_os = "linux")]
    let path = desktop_exec(exe.to_str()?)?;
    #[cfg(not(target_os = "linux"))]
    let path = exe.to_string_lossy();
    auto_launch::AutoLaunchBuilder::new().set_app_name("ccez-keys").set_app_path(&path).build().ok()
}

pub fn login_on() -> bool {
    launcher().and_then(|l| l.is_enabled().ok()).unwrap_or(false)
}

pub fn set_login(on: bool) {
    if let Some(l) = launcher() {
        let r = if on { l.enable() } else { l.disable() };
        if let Err(e) = r {
            crate::pc::log("warn", &format!("login: {e}"));
        }
    }
}

/// On at login from the first start, as decided; the settings change it after.
pub fn first_start() {
    let dir = crate::paths::data();
    let mut p = Prefs::load(&dir);
    if !p.login_set {
        set_login(true);
        p.login_set = true;
        p.save(&dir);
    }
}

struct Settings {
    prefs: Prefs,
    login: bool,
    off: String,
}

const BLUE: Color32 = Color32::from_rgb(14, 111, 224);
const LABEL: Color32 = Color32::from_gray(244);
const DIM: Color32 = Color32::from_gray(181);

fn switch(ui: &mut Ui, label: &str, value: &mut bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
    let mut changed = false;
    if r.clicked() {
        *value = !*value;
        changed = true;
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, label));
    let p = ui.painter();
    p.text(rect.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(14.), LABEL);
    let track = Rect::from_center_size(rect.right_center() - vec2(18., 0.), vec2(35., 21.));
    p.rect_filled(track, 11, if *value { BLUE } else { Color32::from_gray(92) });
    let fraction = ui.ctx().animate_bool(r.id, *value);
    let center = track.center() + vec2(14. * (fraction - 0.5), 0.);
    p.circle_filled(center, 8.7, Color32::WHITE);
    if r.hovered() || r.has_focus() {
        p.rect_stroke(track.expand(1.), 12, (1., DIM), StrokeKind::Outside);
    }
    changed
}

fn languages(ui: &mut Ui, shown: &mut usize) {
    ui.label(egui::RichText::new("Languages shown").color(DIM).size(13.));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    ui.painter().rect_filled(rect, 8, Color32::from_gray(50));
    let w = rect.width() / 6.;
    for (i, n) in [1usize, 2, 4, 6, 8, 0].into_iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(w * i as f32, 0.), vec2(w, rect.height()));
        let label = if n == 0 { "All".into() } else { n.to_string() };
        let button = ui.interact(r, ui.scope_id().with(("languages", n)), Sense::click());
        if button.clicked() {
            *shown = n;
        }
        button.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, *shown == n, label.clone()));
        if n == *shown || button.hovered() || button.has_focus() {
            ui.painter().rect_filled(r.shrink(2.), 6, if n == *shown { BLUE } else { Color32::from_gray(70) });
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.), LABEL);
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let mut changed = false;
        egui::Frame::central_panel(ui.style()).inner_margin(19).fill(Color32::from_gray(31)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing.y = 5.;
            let (title, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
            ui.painter().text(title.left_center(), Align2::LEFT_CENTER, "Keys Translate", FontId::proportional(19.), LABEL);
            ui.separator();
            let mut active = !self.prefs.paused;
            if switch(ui, "Translation previews", &mut active) {
                self.prefs.paused = !active;
                changed = true;
            }
            let before = self.prefs.shown;
            languages(ui, &mut self.prefs.shown);
            changed |= before != self.prefs.shown;
            ui.add_space(5.);
            changed |= switch(ui, "Japanese and Chinese readings", &mut self.prefs.readings);
            ui.separator();
            if switch(ui, "Open at login", &mut self.login) {
                set_login(self.login);
                self.login = login_on();
            }
            ui.add_space(5.);
            ui.label(egui::RichText::new("Excluded apps").color(DIM).size(13.));
            let frame = egui::Frame::new().inner_margin(10).corner_radius(9).fill(Color32::from_gray(22)).stroke((1., Color32::from_gray(60)));
            let edit = egui::TextEdit::multiline(&mut self.off).font(egui::FontId::proportional(14.)).hint_text("One app per line").frame(frame).desired_rows(4).desired_width(f32::INFINITY);
            let edited = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| ui.add(edit).changed()).inner;
            if edited {
                self.prefs.off = self.off.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect();
                changed = true;
            }
        });
        if changed {
            self.prefs.save(&crate::paths::data());
        }
    }
}
pub fn run() {
    let prefs = Prefs::load(&crate::paths::data());
    let off = prefs.off.join("\n");
    let options =
        eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("Keys Translate").with_inner_size([406., 395.]).with_min_inner_size([336., 390.]), ..Default::default() };
    let _ = eframe::run_native(
        "Keys Translate",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            super::app::fonts(&cc.egui_ctx);
            Ok(Box::new(Settings { prefs, login: login_on(), off }))
        }),
    );
}
