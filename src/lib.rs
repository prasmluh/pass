mod vault;

use eframe::egui::{self, Button, Color32, RichText, TextEdit};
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
        Box::new(move |cc| {
            setup_style(&cc.egui_ctx);
            Ok(Box::new(App::new(handle, dir)))
        }),
    )
    .unwrap();
}

/// Ukuran huruf dan tombol besar supaya nyaman disentuh jari.
fn setup_style(ctx: &egui::Context) {
    use egui::{FontId, TextStyle};
    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(30.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(20.0));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(20.0));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(20.0));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(16.0));
    style.spacing.item_spacing = egui::vec2(10.0, 12.0);
    style.spacing.button_padding = egui::vec2(14.0, 12.0);
    style.spacing.interact_size.y = 44.0;
    ctx.set_style(style);
    ctx.set_visuals(egui::Visuals::dark());
}

struct Session {
    vault: Vault,
    data: Data,
    new: Entry,
    reveal: Option<usize>,
    confirm_del: Option<usize>,
    search: String,
    adding: bool,
    err: String,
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
                self.session = Some(Session {
                    vault,
                    data,
                    new: Entry::default(),
                    reveal: None,
                    confirm_del: None,
                    search: String::new(),
                    adding: false,
                    err: String::new(),
                });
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
            self.session = None;
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        let mut lock = false;
        let mut submit = false;

        // Margin atas/bawah supaya tidak tertutup status bar & tombol navigasi
        let frame = egui::Frame::central_panel(&ctx.style()).inner_margin(egui::Margin {
            left: 16.0,
            right: 16.0,
            top: 40.0,
            bottom: 40.0,
        });

        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let w = ui.available_width();
                match self.session.as_mut() {
                    // ---------- LAYAR KUNCI ----------
                    None => {
                        let exists = vault::exists(&self.path);
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.heading("🔐 SecureVault");
                        });
                        ui.add_space(8.0);
                        ui.label(if exists {
                            "Masukkan master password"
                        } else {
                            "Buat master password (min. 12 karakter)"
                        });
                        let r = ui.add_sized(
                            [w, 52.0],
                            TextEdit::singleline(&mut self.master)
                                .password(true)
                                .hint_text("Master password"),
                        );
                        let enter = exists
                            && r.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if !exists {
                            ui.add_sized(
                                [w, 52.0],
                                TextEdit::singleline(&mut self.confirm)
                                    .password(true)
                                    .hint_text("Ulangi password"),
                            );
                        }
                        let label = if exists { "Buka" } else { "Buat vault" };
                        if ui.add_sized([w, 52.0], Button::new(label)).clicked() || enter {
                            submit = true;
                        }
                        if !self.msg.is_empty() {
                            ui.colored_label(Color32::LIGHT_RED, &self.msg);
                        }
                    }

                    // ---------- LAYAR VAULT ----------
                    Some(s) => {
                        ui.horizontal(|ui| {
                            ui.heading("🔐 Vault");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Kunci").clicked() {
                                    lock = true;
                                }
                            });
                        });

                        ui.add_sized(
                            [w, 44.0],
                            TextEdit::singleline(&mut s.search).hint_text("🔍 Cari..."),
                        );

                        let add_label = if s.adding { "Batal" } else { "＋ Tambah entri" };
                        if ui.add_sized([w, 48.0], Button::new(add_label)).clicked() {
                            s.adding = !s.adding;
                        }

                        if s.adding {
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let fw = ui.available_width();
                                ui.label("Judul");
                                ui.add_sized([fw, 44.0], TextEdit::singleline(&mut s.new.title));
                                ui.label("Username / email");
                                ui.add_sized([fw, 44.0], TextEdit::singleline(&mut s.new.username));
                                ui.label("Password");
                                ui.add_sized([fw, 44.0], TextEdit::singleline(&mut s.new.password));
                                if ui.add_sized([fw, 44.0], Button::new("🎲 Acak 20 karakter")).clicked() {
                                    s.new.password = vault::generate(20);
                                }
                                if ui.add_sized([fw, 48.0], Button::new("Simpan")).clicked() {
                                    if s.new.title.trim().is_empty() {
                                        s.err = "Judul wajib diisi".into();
                                    } else {
                                        s.data.entries.push(std::mem::take(&mut s.new));
                                        match s.vault.save(&s.data) {
                                            Ok(_) => {
                                                s.err.clear();
                                                s.adding = false;
                                            }
                                            Err(e) => s.err = e,
                                        }
                                    }
                                }
                            });
                        }

                        if !s.err.is_empty() {
                            ui.colored_label(Color32::LIGHT_RED, &s.err);
                        }

                        ui.separator();

                        let q = s.search.to_lowercase();
                        let mut del: Option<usize> = None;

                        for (i, e) in s.data.entries.iter().enumerate() {
                            if !q.is_empty() && !e.title.to_lowercase().contains(&q) {
                                continue;
                            }
                            ui.push_id(i, |ui| {
                                egui::Frame::group(ui.style()).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new(&e.title).strong().size(22.0));
                                    if !e.username.is_empty() {
                                        ui.label(&e.username);
                                    }
                                    let shown = s.reveal == Some(i);
                                    ui.monospace(if shown { e.password.as_str() } else { "••••••••••••" });
                                    ui.horizontal_wrapped(|ui| {
                                        let t = if shown { "Sembunyi" } else { "Tampilkan" };
                                        if ui.button(t).clicked() {
                                            s.reveal = if shown { None } else { Some(i) };
                                        }
                                        if ui.button("Salin").clicked() {
                                            ui.ctx().copy_text(e.password.clone());
                                        }
                                        let asking = s.confirm_del == Some(i);
                                        let b = if asking {
                                            Button::new("Yakin hapus?").fill(Color32::from_rgb(140, 40, 40))
                                        } else {
                                            Button::new("Hapus")
                                        };
                                        if ui.add(b).clicked() {
                                            if asking {
                                                del = Some(i);
                                            } else {
                                                s.confirm_del = Some(i);
                                            }
                                        }
                                    });
                                });
                            });
                        }

                        if let Some(i) = del {
                            s.data.entries.remove(i);
                            s.reveal = None;
                            s.confirm_del = None;
                            if let Err(e) = s.vault.save(&s.data) {
                                s.err = e;
                            }
                        }

                        if s.data.entries.is_empty() {
                            ui.label("Belum ada entri. Ketuk “＋ Tambah entri”.");
                        }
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
