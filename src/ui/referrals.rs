//! Referral Codes: your personal invite code, its share link, its stats and the
//! players who signed up with it. Mirrors the site's `/referrals` page.

use eframe::egui::{self, Color32, RichText, Ui};

use crate::api::models;
use crate::app::{App, Load, WriteAction};
use crate::ui::{self, failed, h1, h2, waiting, Ctx, GOLD, GREEN, MUTED};

pub fn show(app: &mut App, cx: &Ctx, ui: &mut Ui) {
    app.load_referrals();

    h1(ui, "Referral Codes");
    ui.add_space(8.0);

    match app.referrals.data.clone() {
        Load::Ready(info) => {
            if info.code.is_empty() {
                create_form(app, ui, &info);
            } else {
                code_panel(app, cx, ui, &info);
            }
        }
        Load::Err(error) => {
            failed(ui, &error);
            if ui.button("Retry").clicked() {
                app.referrals.data = Load::Idle;
                app.load_referrals();
            }
        }
        Load::Busy | Load::Idle => waiting(ui, "your referral code"),
    }
}

/// No code yet: pick one and claim it. The site asks for one code per account.
fn create_form(app: &mut App, ui: &mut Ui, info: &models::ReferralInfo) {

    h2(ui, "Create your referral code");
    ui::card_frame().show(ui, |ui| {
        ui.set_max_width(560.0);
        ui.label(
            RichText::new(format!(
                "Pick any code you want. It belongs to your account only, so nobody else can claim it. When someone signs up with your code, they get {} Robux, and you get {} Robux.",
                ui::money(info.signup_bonus_robux as i64),
                ui::money(info.reward_robux as i64)
            ))
            .size(13.0),
        );
        ui.add_space(8.0);
        ui::eyebrow(ui, "Your code");
        let response = ui.add(
            egui::TextEdit::singleline(&mut app.referrals.code_input)
                .hint_text("e.g. HEX")
                .desired_width(260.0),
        );
        if response.changed() {
            app.referrals.code_input = app.referrals.code_input.to_uppercase();
        }
        let code = app.referrals.code_input.trim().to_string();
        let problem = code_problem(&code);
        if !code.is_empty() {
            if let Some(problem) = problem {
                ui.label(RichText::new(problem).size(12.0).color(ui::DANGER));
            }
        }
        ui.add_space(4.0);
        let button = ui.add_enabled(
            !code.is_empty() && problem.is_none(),
            egui::Button::new(RichText::new("Create Code").font(ui::semibold(13.5))),
        );
        if button.clicked() {
            app.ask(WriteAction::CreateReferral { code });
        }
    });
}

/// The code you claimed: share link, stats and recent signups.
fn code_panel(app: &mut App, cx: &Ctx, ui: &mut Ui, info: &models::ReferralInfo) {
    if !info.is_active {
        ui::banner(
            ui,
            "This code is disabled right now, so new signups cannot use it.",
            GOLD,
        );
        ui.add_space(8.0);
    }

    ui.label(
        RichText::new(format!("Your code {} is live!", info.code))
            .font(ui::display(22.0))
            .color(ui::INK),
    );
    ui.add_space(4.0);
    ui.add_space(10.0);

    let link = format!(
        "{}/?ref={}",
        app.api.origin().trim_end_matches('/'),
        info.code
    );
    let copied_id = egui::Id::new("referral-copied");

    ui::card_frame().show(ui, |ui| {
        ui.set_max_width(620.0);
        ui::eyebrow(ui, "Your referral code");
        ui.add_space(2.0);
        ui.label(
            RichText::new(&info.code)
                .font(ui::display(30.0))
                .color(ui::accent()),
        );
        ui.add_space(6.0);
        ui::eyebrow(ui, "Share link");
        ui.add_space(2.0);
        ui.label(RichText::new(&link).size(13.0).color(ui::INK));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui::primary_button(ui, "Copy link").clicked() {
                ui.ctx().copy_text(link.clone());
                let now = ui.input(|input| input.time);
                ui.data_mut(|data| data.insert_temp(copied_id, now));
            }
            let copied_at = ui
                .data(|data| data.get_temp::<f64>(copied_id))
                .unwrap_or(-10.0);
            if ui.input(|input| input.time) - copied_at < 2.0 {
                ui.label(RichText::new("Copied!").size(12.5).color(GREEN));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
            }
        });
        ui.add_space(4.0);
    });

    ui.add_space(4.0);
    ui::wrap(ui, |ui| {
        stat_card(
            ui,
            "Players Referred",
            &ui::money(info.signups as i64),
            "",
            ui::INK,
        );
        stat_card(
            ui,
            "You Earned",
            &format!("{} R$", ui::money(info.earned_robux as i64)),
            &format!("{} Robux per signup", ui::money(info.reward_robux as i64)),
            GOLD,
        );
        stat_card(
            ui,
            "Robux They Get",
            &format!("{} R$", ui::money(info.signup_bonus_robux as i64)),
            "Per new signup",
            GREEN,
        );
    });

    h2(ui, "Recent signups");
    if info.recent.is_empty() {
        return;
    }

    let mut open_profile: Option<u64> = None;
    egui::Grid::new("referral-signups")
        .num_columns(3)
        .spacing(egui::vec2(26.0, 6.0))
        .striped(true)
        .show(ui, |ui| {
            ui::eyebrow(ui, "Player");
            ui::eyebrow(ui, "Signed Up");
            ui::eyebrow(ui, "Reward");
            ui.end_row();
            for signup in &info.recent {
                let name = if signup.username.is_empty() {
                    format!("#{}", signup.user_id)
                } else {
                    signup.username.clone()
                };
                if signup.user_id != 0
                    && ui::player_card::link(
                        ui,
                        cx,
                        signup.user_id,
                        RichText::new(&name).size(13.0).strong(),
                    )
                    .clicked()
                {
                    open_profile = Some(signup.user_id);
                } else if signup.user_id == 0 {
                    ui.label(RichText::new(&name).size(13.0).strong());
                }
                ui.label(short_date(&signup.joined_at));
                ui.label(
                    RichText::new(format!("+{} R$", ui::money(signup.reward_robux as i64)))
                        .color(GOLD),
                );
                ui.end_row();
            }
        });
    if let Some(id) = open_profile {
        app.open_profile(id);
    }
}

fn stat_card(ui: &mut Ui, label: &str, value: &str, sub: &str, color: Color32) {
    ui::tile(ui, 180.0, |ui| {
        ui::eyebrow(ui, label);
        ui.label(RichText::new(value).font(ui::display(24.0)).color(color));
        if !sub.is_empty() {
            ui.label(RichText::new(sub).size(11.5).color(MUTED));
        }
    });
}

/// Why a typed code cannot be sent, in the site's own words.
fn code_problem(code: &str) -> Option<&'static str> {
    if code.is_empty() {
        return Some("Enter a code first.");
    }
    let count = code.chars().count();
    if !(3..=32).contains(&count) {
        return Some("Code must be between 3-32 characters.");
    }
    if !code
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Some("Code can only contain letters, numbers, dashes and underscores.");
    }
    None
}

/// `2026-12-20T19:00:00Z` -> `2026-12-20`.
fn short_date(text: &str) -> String {
    if text.trim().is_empty() {
        return "—".to_string();
    }
    let date: String = text.chars().take(10).collect();
    if date.is_empty() {
        "—".to_string()
    } else {
        date
    }
}
