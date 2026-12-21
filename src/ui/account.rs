//! App account gate (sign in / sign up with an invite) and the owner's
//! Invites screen.

use std::time::Duration;

use eframe::egui::{self, RichText, Ui};

use crate::app::{App, Load};
use crate::ui;

fn field(ui: &mut Ui, value: &mut String, hint: &str, password: bool) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .password(password)
            .hint_text(hint)
            .margin(egui::Margin::symmetric(10.0, 8.0))
            .desired_width(f32::INFINITY),
    )
}

fn copy_button(ui: &mut Ui, link: &str, id: egui::Id, label: &str) {
    if ui.button(label).clicked() {
        ui.ctx().copy_text(link.to_string());
        let now = ui.input(|input| input.time);
        ui.data_mut(|data| data.insert_temp(id, now));
    }
    let copied_at = ui.data(|data| data.get_temp::<f64>(id)).unwrap_or(-10.0);
    if ui.input(|input| input.time) - copied_at < 2.0 {
        ui.label(RichText::new("Copied!").size(12.5).color(ui::GREEN));
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
}

pub fn gate(app: &mut App, ctx: &egui::Context) {
    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(ui::bg()))
        .show(ctx, |ui| {
            ui.add_space(64.0);
            ui.vertical_centered(|ui| {
                ui::brand(ui, 44.0);
                ui.add_space(6.0);
                ui.label(RichText::new("Hexium").font(ui::display(38.0)).color(ui::INK));
                ui.label(
                    RichText::new("a desktop client for hexium.wtf")
                        .size(13.0)
                        .color(ui::MUTED),
                );
                ui.add_space(26.0);
            });

            ui.horizontal_top(|ui| {
                let width = ui.available_width();
                ui.add_space((width - 560.0).max(12.0) / 2.0);
                ui.vertical(|ui| {
                    ui.set_max_width(560.0);
                    let check_error = match &app.account_user {
                        Load::Err(error) => Some(error.clone()),
                        _ => None,
                    };

                    if matches!(app.account_user, Load::Busy) {
                        ui::card_frame()
                            .inner_margin(egui::Margin::same(22.0))
                            .show(ui, |ui| {
                                ui.set_width(516.0);
                                ui.label(RichText::new("Your account").font(ui::display(22.0)));
                                ui.add_space(8.0);
                                ui::waiting(ui, "your account");
                            });
                    } else if let Some(error) = check_error {
                        ui::card_frame()
                            .inner_margin(egui::Margin::same(22.0))
                            .show(ui, |ui| {
                                ui.set_width(516.0);
                                ui.label(
                                    RichText::new("Could not check your account")
                                        .font(ui::display(22.0)),
                                );
                                ui.add_space(6.0);
                                ui::failed(ui, &error);
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    if ui::primary_button(ui, "Try again").clicked() {
                                        app.load_account_me();
                                    }
                                    if ui.button("Sign in again").clicked() {
                                        app.forget_account_token();
                                        app.account_error = None;
                                    }
                                });
                            });
                    } else {
                        ui::card_frame()
                            .inner_margin(egui::Margin::same(22.0))
                            .show(ui, |ui| {
                                ui.set_width(516.0);
                                let tab = app.account_tab;
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(tab == 0, RichText::new("Sign in").size(14.0))
                                        .clicked()
                                        && tab != 0
                                    {
                                        app.account_tab = 0;
                                        app.account_error = None;
                                    }
                                    if ui
                                        .selectable_label(tab == 1, RichText::new("Sign up").size(14.0))
                                        .clicked()
                                        && tab != 1
                                    {
                                        app.account_tab = 1;
                                        app.account_error = None;
                                    }
                                });
                                ui.add_space(6.0);

                                if app.account_tab == 0 {
                                    ui::muted(
                                        ui,
                                        "Use your Hexium client account. This is separate from your \
                                         hexium.wtf session cookie.",
                                    );
                                    ui.add_space(10.0);
                                    ui::eyebrow(ui, "Username");
                                    let name = field(ui, &mut app.account_username, "Username", false);
                                    ui.add_space(4.0);
                                    ui::eyebrow(ui, "Password");
                                    let password = field(ui, &mut app.account_password, "Password", true);
                                    let submitted = (name.lost_focus() || password.lost_focus())
                                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        let clicked =
                                            !app.account_busy && ui::primary_button(ui, "Sign in").clicked();
                                        if clicked || (submitted && !app.account_busy) {
                                            app.account_login();
                                        }
                                        if app.account_busy {
                                            ui.add(egui::Spinner::new().size(14.0).color(ui::accent()));
                                            ui::muted(ui, "Signing in…");
                                        }
                                    });
                                } else {
                                    ui::muted(
                                        ui,
                                        "Sign up needs an invite link from the owner. Paste the whole \
                                         link or just its code below.",
                                    );
                                    ui.add_space(10.0);
                                    ui::eyebrow(ui, "Username");
                                    let name = field(ui, &mut app.account_username, "3 to 24 characters", false);
                                    ui.add_space(4.0);
                                    ui::eyebrow(ui, "Password");
                                    let password = field(ui, &mut app.account_password, "At least 8 characters", true);
                                    ui.add_space(4.0);
                                    ui::eyebrow(ui, "Invite link or code");
                                    let invite = field(ui, &mut app.account_invite, "https://…/invite/… or code", false);
                                    let submitted = (name.lost_focus() || password.lost_focus() || invite.lost_focus())
                                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        let clicked = !app.account_busy
                                            && ui::primary_button(ui, "Create account").clicked();
                                        if clicked || (submitted && !app.account_busy) {
                                            app.account_register();
                                        }
                                        if app.account_busy {
                                            ui.add(egui::Spinner::new().size(14.0).color(ui::accent()));
                                            ui::muted(ui, "Creating your account…");
                                        }
                                    });
                                }

                                if let Some(error) = app.account_error.clone() {
                                    ui.add_space(6.0);
                                    ui::failed(ui, &error);
                                }
                            });
                    }

                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!("Account server: {}", app.account.base()))
                            .size(11.0)
                            .color(ui::FAINT),
                    );
                });
            });
        });
}

pub fn invites(app: &mut App, _cx: &ui::Ctx, ui: &mut Ui) {
    ui::h1(ui, "Invites");
    ui.add_space(4.0);
    if !app.is_owner() {
        ui::muted(ui, "Only the owner can manage invite links.");
        return;
    }
    ui::muted(
        ui,
        "Each link creates one account. Send a link to someone you want to invite. \
         They paste it in the Sign up screen.",
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let clicked = !app.invite_busy && ui::primary_button(ui, "Create invite link").clicked();
        if clicked {
            app.create_invite();
        }
        if app.invite_busy {
            ui.add(egui::Spinner::new().size(14.0).color(ui::accent()));
            ui::muted(ui, "Working…");
        }
    });
    if let Some(error) = app.invite_error.clone() {
        ui.add_space(6.0);
        ui::failed(ui, &error);
    }

    if let Some(invite) = app.created_invite.clone() {
        ui.add_space(12.0);
        ui::card_frame().show(ui, |ui| {
            ui.set_max_width(620.0);
            ui::eyebrow(ui, "New invite link");
            ui.add_space(2.0);
            ui.label(RichText::new(&invite.link).size(13.5).color(ui::INK));
            ui.add_space(4.0);
            copy_button(ui, &invite.link, egui::Id::new("invite-copied-new"), "Copy link");
        });
    }

    ui::h2(ui, "All invites");
    let state = app.invites.clone();
    match state {
        Load::Idle | Load::Busy => {
            ui::waiting(ui, "invites");
        }
        Load::Err(error) => {
            ui::failed(ui, &error);
        }
        Load::Ready(list) if list.is_empty() => {
            ui::muted(ui, "No invites yet.");
        }
        Load::Ready(list) => {
            let mut revoke: Option<i64> = None;
            for invite in list {
                ui::card_frame().show(ui, |ui| {
                    ui.set_max_width(620.0);
                    let (label, color) = if invite.revoked_at.is_some() {
                        ("REVOKED", ui::DANGER)
                    } else if invite.used_at.is_some() {
                        ("USED", ui::MUTED)
                    } else {
                        ("UNUSED", ui::GREEN)
                    };
                    ui.horizontal(|ui| {
                        ui::pill(ui, label, color);
                        ui.label(RichText::new(&invite.code).monospace().size(12.0).color(ui::INK));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if invite.active() && ui.small_button("Revoke").clicked() {
                                revoke = Some(invite.id);
                            }
                        });
                    });
                    ui.label(RichText::new(&invite.link).size(11.5).color(ui::MUTED));
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        if invite.active() {
                            copy_button(
                                ui,
                                &invite.link,
                                egui::Id::new(("invite-copied", invite.id)),
                                "Copy link",
                            );
                        }
                        if let Some(user) = &invite.used_by {
                            ui::muted(ui, &format!("Used by {user}"));
                        }
                        if invite.revoked_at.is_some() {
                            ui::muted(ui, "This link no longer works.");
                        }
                    });
                });
                ui.add_space(8.0);
            }
            if let Some(id) = revoke {
                app.revoke_invite(id);
            }
        }
    }
}
