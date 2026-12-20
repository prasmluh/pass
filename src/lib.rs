mod vault;

use eframe::egui;
use std::{path::PathBuf, time::{Duration, Instant}};
use vault::{Data, Entry, Vault};
use winit::platform::android::{activity::AndroidApp, EventLoopBuilderExtAndroid};
use zeroize::Zeroize;

const AUTO_LOCK: Duration = Duration::from_secs(60);

#[no_mangle]
fn android_main(app: AndroidApp) {
    let dir = app.internal_data_path().unwrap_or_else(|| PathBuf::from("."));
    let handle = app.clone();
    let opts = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |b| {
            b.with_android_app(app);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "SecureVault",
        opts,
        Box::new(move |_cc| Ok(Box::new(App::new(handle, dir)))),
    )
    .unwrap();
}

struct Session {
    vault: Vault,
    data: Data,
    new: Entry,
    reveal: Option<usize>,
}

struct App {
    android: AndroidApp,
    path: PathBuf,
    master: String,
    confirm: String,
    msg: String,
    session: Option<Session>,
    last: Instant,
    kb: bool,
}

impl App {
    fn new(android: AndroidApp, dir: PathBuf) -> Self {
        Self {
            android,
            path: dir.join("vault.bin"),
            master: String::new(),
            confirm: String::new(),
            msg: String::new(),
            session: None,
            last: Instant::now(),
            kb: false,
        }
    }

    fn submit(&mut self) {
        let r = if vault::exists(&self.path) {
            vault::open(&self.path, &self.master)
        } else if self.master.chars().count() < 12 {
            Err("Minimal 12 karakter".to_string())
        } else if self.master != self.confirm {
            Err("Konfirmasi tidak cocok".to_string())
        } else {
            vault::create(&self.path, &self.master)
        };
        match r {
            Ok((vault, data)) => {
                self.session = Some(Session { vault, data, new: Entry::default(), reveal: None });
                self.msg.clear();
            }
            Err(e) => self.msg = e,
        }
        self.master.zeroize();
        self.confirm.zeroize();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        if ctx.input(|i| i.pointer.any_down() || !i.events.is_empty()) {
            self.last = Instant::now();
        }
        if self.session.is_some() && self.last.elapsed() > AUTO_LOCK {
            self.session = None; // Drop -> kunci & data di-zeroize
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        let mut lock = false;
        let mut submit = false;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(24.0); // jarak dari status bar
            egui::ScrollArea::vertical().show(ui, |ui| match self.session.as_mut() {
                None => {
                    let exists = vault::exists(&self.path);
                    ui.heading("🔐 SecureVault");
                    ui.label(if exists { "Masukkan master password" } else { "Buat master password (min. 12 karakter)" });
                    ui.add(egui::TextEdit::singleline(&mut self.master).password(true).hint_text("Master password"));
                    if !exists {
                        ui.add(egui::TextEdit::singleline(&mut self.confirm).password(true).hint_text("Ulangi password"));
                    }
                    if ui.button(if exists { "Buka" } else { "Buat vault" }).clicked() {
                        submit = true;
                    }
                    if !self.msg.is_empty() {
                        ui.colored_label(egui::Color32::LIGHT_RED, &self.msg);
                    }
                }
                Some(s) => {
                    ui.horizontal(|ui| {
                        ui.heading("🔐 Vault");
                        if ui.button("Kunci").clicked() {
                            lock = true;
                        }
                    });
                    ui.separator();
                    ui.text_edit_singleline(&mut s.new.title);
                    ui.label("↑ Judul");
                    ui.text_edit_singleline(&mut s.new.username);
                    ui.label("↑ Username");
                    ui.add(egui::TextEdit::singleline(&mut s.new.password).hint_text("Password"));
                    ui.horizontal(|ui| {
                        if ui.button("Acak 20").clicked() {
                            s.new.password = vault::generate(20);
                        }
                        if ui.button("Simpan").clicked() && !s.new.title.is_empty() {
                            s.data.entries.push(std::mem::take(&mut s.new));
                            if let Err(e) = s.vault.save(&s.data) {
                                self.msg = e;
                            }
                        }
                    });
                    ui.separator();

                    let mut del = None;
                    for (i, e) in s.data.entries.iter().enumerate() {
                        ui.push_id(i, |ui| {
                            egui::CollapsingHeader::new(&e.title).show(ui, |ui| {
                                ui.label(format!("User: {}", e.username));
                                let shown = s.reveal == Some(i);
                                ui.monospace(if shown { e.password.as_str() } else { "••••••••••" });
                                ui.horizontal(|ui| {
                                    if ui.button(if shown { "Sembunyi" } else { "Tampilkan" }).clicked() {
                                        s.reveal = if shown { None } else { Some(i) };
                                    }
                                    if ui.button("Salin").clicked() {
                                        ui.ctx().copy_text(e.password.clone());
                                    }
                                    if ui.button("Hapus").clicked() {
                                        del = Some(i);
                                    }
                                });
                            });
                        });
                    }
                    if let Some(i) = del {
                        s.data.entries.remove(i);
                        s.reveal = None;
                        if let Err(e) = s.vault.save(&s.data) {
                            self.msg = e;
                        }
                    }
                    if !self.msg.is_empty() {
                        ui.colored_label(egui::Color32::LIGHT_RED, &self.msg);
                    }
                }
            });
        });

        if submit {
            self.submit();
        }
        if lock {
            self.session = None;
        }

        // Keyboard virtual Android
        let want = ctx.wants_keyboard_input();
        if want != self.kb {
            self.kb = want;
            if want {
                self.android.show_soft_input(false);
            } else {
                self.android.hide_soft_input(false);
            }
        }
    }
}
