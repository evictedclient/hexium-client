//! The Toy Store: boxes with random items. Shows each box's price, odds and
//! what you already own, buys boxes after a confirmation, then reveals the
//! receipt card by card like the site does.

use eframe::egui::{self, Color32, RichText, Ui};

use crate::api::models;
use crate::app::{new_request_id, App, Load, WriteAction};
use crate::ui::{self, failed, h1, h2, muted, waiting, Ctx, GOLD, GREEN, MUTED};

pub fn show(app: &mut App, cx: &Ctx, ui: &mut Ui) {
    app.load_toy_store();
    app.load_toy_recent();

    h1(ui, "Toy Store");
    muted(
        ui,
        "Boxes with random items. Each box shows its price, the odds and what you already own.",
    );
    ui.add_space(8.0);

    receipt(app, cx, ui);

    match app.toys.data.clone() {
        Load::Ready(store) => {
            if !store.enabled {
                ui::banner(ui, "The Toy Store is closed.", GOLD);
            } else if let Some(slug) = app.toys.selected.clone() {
                match store.box_by_slug(&slug) {
                    Some(shop_box) => box_page(app, cx, ui, &store, shop_box),
                    None => app.toys.selected = None,
                }
            } else {
                box_list(app, ui, &store);
            }
            recent(app, cx, ui, &store);
        }
        Load::Err(error) => {
            failed(ui, &error);
            if ui.button("Retry").clicked() {
                app.toys.data = Load::Idle;
                app.load_toy_store();
            }
        }
        Load::Busy | Load::Idle => waiting(ui, "the Toy Store"),
    }
}

/// All boxes on sale. Clicking one opens its page.
fn box_list(app: &mut App, ui: &mut Ui, store: &models::ToyStore) {
    if store.boxes.is_empty() {
        muted(ui, "No boxes are on sale right now.");
        return;
    }
    let owned = store.owned_set();
    let mut open: Option<String> = None;
    h2(ui, "Boxes");
    ui::wrap(ui, |ui| {
        for shop_box in &store.boxes {
            let (have, total) = shop_box.collected(&owned);
            let selected = app.toys.selected.as_deref() == Some(shop_box.slug.as_str());
            let clicked = ui::tile_button(ui, 220.0, selected, |ui| {
                ui.label(RichText::new(&shop_box.name).font(ui::semibold(15.0)));
                ui.horizontal(|ui| {
                    if store.featured == shop_box.slug {
                        ui::pill(ui, "Featured", ui::accent());
                    }
                    if !shop_box.shelf.is_empty() {
                        ui.label(RichText::new(&shop_box.shelf).size(11.0).color(MUTED));
                    }
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} R$", ui::money(shop_box.price as i64)))
                            .font(ui::display(17.0))
                            .color(GOLD),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if shop_box.out_of_stock() {
                            ui.label(RichText::new("Out of stock").size(11.5).color(MUTED));
                        } else {
                            ui.label(
                                RichText::new(format!("{have} of {total} collected"))
                                    .size(11.5)
                                    .color(if have == total { GREEN } else { MUTED }),
                            );
                        }
                    });
                });
                if !shop_box.description.is_empty() {
                    ui.label(RichText::new(&shop_box.description).size(11.5).color(MUTED));
                }
            });
            if clicked.clicked() {
                open = Some(shop_box.slug.clone());
            }
        }
    });
    if let Some(slug) = open {
        app.toys.selected = Some(slug);
    }
}

/// One box: price, Buy buttons for each pack size, the odds table and the
/// collector's checklist.
fn box_page(
    app: &mut App,
    cx: &Ctx,
    ui: &mut Ui,
    store: &models::ToyStore,
    shop_box: &models::ToyBox,
) {
    if ui.button("‹ Toy Store").clicked() {
        app.toys.selected = None;
        return;
    }
    ui.add_space(4.0);

    let owned = store.owned_set();
    let (have, total) = shop_box.collected(&owned);

    ui.vertical(|ui| {
        ui.set_max_width(560.0);
        if !shop_box.shelf.is_empty() {
            ui::eyebrow(ui, &shop_box.shelf);
        }
        ui.label(RichText::new(&shop_box.name).font(ui::display(26.0)).color(ui::INK));
        if !shop_box.description.is_empty() {
            ui.add_space(2.0);
            ui.label(RichText::new(&shop_box.description).size(13.0));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui::eyebrow(ui, "Price");
            ui.label(
                RichText::new(format!("{} R$", ui::money(shop_box.price as i64)))
                    .font(ui::display(22.0))
                    .color(GOLD),
            );
            ui.label(RichText::new("per box").size(12.0).color(MUTED));
        });
        ui.add_space(4.0);

        if shop_box.out_of_stock() {
            muted(ui, "This box has no items yet.");
        } else {
            let complete = have == total && total > 0;
            muted(ui, &format!("{have} of {total} collected."));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for count in &store.batches {
                    let total_price = shop_box.price.saturating_mul(*count as u64);
                    let label = if *count == 1 {
                        "Buy".to_string()
                    } else {
                        format!("Buy {count}")
                    };
                    let response = ui.add_enabled(
                        !complete,
                        egui::Button::new(RichText::new(label).font(ui::semibold(13.5))),
                    );
                    let response = if complete {
                        response.on_disabled_hover_text("You already own every item in this box.")
                    } else {
                        response.on_hover_text(format!(
                            "{} R$ for {count} box(es)",
                            ui::money(total_price as i64)
                        ))
                    };
                    if response.clicked() {
                        app.ask(WriteAction::BuyToyBox {
                            slug: shop_box.slug.clone(),
                            name: shop_box.name.clone(),
                            count: *count,
                            price: shop_box.price,
                            revision: store.revision,
                            request_id: new_request_id(),
                        });
                    }
                }
            });
            if store.batches.is_empty() {
                muted(ui, "No pack size is offered right now.");
            }
        }
    });

    h2(ui, "Box Odds");
    if shop_box.tiers.is_empty() {
        muted(ui, "No odds are listed for this box.");
    } else {
        egui::Grid::new("toy-odds")
            .num_columns(4)
            .spacing(egui::vec2(26.0, 6.0))
            .striped(true)
            .show(ui, |ui| {
                ui::eyebrow(ui, "Rarity");
                ui::eyebrow(ui, "Chance");
                ui::eyebrow(ui, "Collected");
                ui::eyebrow(ui, "Repeat refund");
                ui.end_row();
                for tier in &shop_box.tiers {
                    ui::pill(ui, &tier.name, rarity_color(&tier.name));
                    ui.label(format!("{}%", percent(tier.chance)));
                    let got = tier.ids.iter().filter(|id| owned.contains(id)).count();
                    ui.label(format!("{got} of {}", tier.ids.len()));
                    ui.label(format!("{}%", percent(tier.refund)));
                    ui.end_row();
                }
            });
        muted(
            ui,
            "Each box draws one item at the odds shown above. Items within a rarity are equally likely. Duplicate refunds round down to whole Robux.",
        );
    }

    h2(ui, &format!("Collector's checklist ({have} of {total})"));
    if total == 0 {
        muted(ui, "This box has no items yet.");
        return;
    }
    let mut open_item: Option<(u64, String)> = None;
    ui::wrap(ui, |ui| {
        // Rarest last, as the site orders the checklist.
        for tier in shop_box.tiers.iter().rev() {
            for id in &tier.ids {
                let icon = store.icons.get(id).cloned();
                let name = store
                    .assets
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| format!("#{id}"));
                let owned_one = owned.contains(id);
                ui::tile(ui, 128.0, |ui| {
                    app.thumbs.show(ui, cx, icon.as_deref(), egui::vec2(104.0, 104.0));
                    if ui::item_card::link(ui, cx, *id, RichText::new(&name).size(11.5).strong())
                        .clicked()
                    {
                        open_item = Some((*id, name.clone()));
                    }
                    ui.horizontal(|ui| {
                        ui::pill(ui, &tier.name, rarity_color(&tier.name));
                        if owned_one {
                            ui.label(RichText::new("✓").size(12.0).color(GREEN))
                                .on_hover_text("Owned");
                        }
                    });
                });
            }
        }
    });
    if let Some((id, name)) = open_item {
        app.open_item(id, &name);
    }
}

/// Recent pulls by everyone, newest first, as far as the store's limit allows.
fn recent(app: &mut App, cx: &Ctx, ui: &mut Ui, store: &models::ToyStore) {
    if store.recent_limit == 0 {
        return;
    }
    let Load::Ready(page) = app.toys.recent.clone() else {
        return;
    };
    if page.items.is_empty() {
        return;
    }
    let limit = store.recent_limit.max(1) as usize;
    h2(ui, "Recent pulls");
    let mut open_item: Option<(u64, String)> = None;
    ui::wrap(ui, |ui| {
        for pull in page.items.iter().take(limit) {
            let icon = page.icons.get(&pull.asset_id).cloned();
            let box_name = store
                .box_by_slug(&pull.slug)
                .map(|shop_box| shop_box.name.clone())
                .unwrap_or_else(|| pull.slug.clone());
            ui::tile(ui, 156.0, |ui| {
                app.thumbs.show(ui, cx, icon.as_deref(), egui::vec2(132.0, 132.0));
                if ui::item_card::link(
                    ui,
                    cx,
                    pull.asset_id,
                    RichText::new(&pull.name).size(11.5).strong(),
                )
                .clicked()
                {
                    open_item = Some((pull.asset_id, pull.name.clone()));
                }
                if !pull.username.is_empty() {
                    ui.label(RichText::new(&pull.username).size(11.0).color(MUTED));
                }
                ui.horizontal(|ui| {
                    if !pull.rarity.is_empty() {
                        ui::pill(ui, &pull.rarity, rarity_color(&pull.rarity));
                    }
                    if !box_name.is_empty() {
                        ui.label(RichText::new(&box_name).size(10.5).color(ui::FAINT));
                    }
                });
            });
        }
    });
    if let Some((id, name)) = open_item {
        app.open_item(id, &name);
    }
}

/// The receipt of the last purchase: one card at a time, then all of them.
fn receipt(app: &mut App, cx: &Ctx, ui: &mut Ui) {
    let Some(view) = app.toys.receipt.clone() else {
        return;
    };
    let pulls = &view.receipt.pulls;
    let total = pulls.len();
    let shown = if total == 0 { 0 } else { view.shown.clamp(1, total) };
    let last = shown >= total;
    let mut close = false;
    let mut next = false;
    let mut open_item: Option<(u64, String)> = None;

    ui::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("You opened \"{}\"", view.box_name))
                    .font(ui::display(19.0)),
            );
            if total > 1 && !last {
                muted(ui, &format!("Card {shown} of {total}"));
            }
        });
        ui.add_space(4.0);

        if total == 0 {
            muted(ui, "No items came back in this receipt.");
        } else if last && total > 1 {
            ui::wrap(ui, |ui| {
                for pull in pulls {
                    let icon = view.receipt.icons.get(&pull.id).cloned();
                    let name = if pull.name.is_empty() {
                        format!("#{}", pull.id)
                    } else {
                        pull.name.clone()
                    };
                    ui::tile(ui, 128.0, |ui| {
                        app.thumbs.show(ui, cx, icon.as_deref(), egui::vec2(104.0, 104.0));
                        if ui::item_card::link(ui, cx, pull.id, RichText::new(&name).size(11.5).strong())
                            .clicked()
                        {
                            open_item = Some((pull.id, name.clone()));
                        }
                        if !pull.rarity.is_empty() {
                            ui::pill(ui, &pull.rarity, rarity_color(&pull.rarity));
                        }
                        if pull.duplicate {
                            ui.label(
                                RichText::new(format!("Repeat +{} R$", ui::money(pull.refund as i64)))
                                    .size(11.0)
                                    .color(GOLD),
                            );
                        }
                    });
                }
            });
        } else if let Some(pull) = pulls.get(shown.saturating_sub(1)) {
            let icon = view.receipt.icons.get(&pull.id).cloned();
            let name = if pull.name.is_empty() {
                format!("#{}", pull.id)
            } else {
                pull.name.clone()
            };
            ui::tile(ui, 220.0, |ui| {
                app.thumbs.show(ui, cx, icon.as_deref(), egui::vec2(196.0, 196.0));
                if ui::item_card::link(ui, cx, pull.id, RichText::new(&name).size(12.5).strong())
                    .clicked()
                {
                    open_item = Some((pull.id, name.clone()));
                }
                if !pull.rarity.is_empty() {
                    ui::pill(ui, &pull.rarity, rarity_color(&pull.rarity));
                }
                if pull.duplicate {
                    ui.label(
                        RichText::new(format!("Repeat +{} R$", ui::money(pull.refund as i64)))
                            .size(11.5)
                            .color(GOLD),
                    );
                }
            });
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if total > 1 && !last && ui::primary_button(ui, "Next card").clicked() {
                next = true;
            }
            if ui.button(if last { "Done" } else { "Close" }).clicked() {
                close = true;
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "Balance {} R$",
                    ui::money(view.receipt.balance as i64)
                ))
                .font(ui::semibold(13.0))
                .color(GOLD),
            );
        });
    });
    ui.add_space(8.0);

    if let Some((id, name)) = open_item {
        app.open_item(id, &name);
    }
    if next {
        if let Some(view) = app.toys.receipt.as_mut() {
            view.shown += 1;
        }
    }
    if close {
        app.toys.receipt = None;
    }
}

/// Colour of a rarity pill: the tier names the site uses.
fn rarity_color(name: &str) -> Color32 {
    match name.to_ascii_lowercase().as_str() {
        "elite" => GOLD,
        "epic" => Color32::from_rgb(190, 122, 255),
        "rare" => Color32::from_rgb(77, 163, 255),
        "uncommon" => GREEN,
        _ => MUTED,
    }
}

/// A percentage without a needless ".0".
fn percent(value: f64) -> String {
    if (value - value.round()).abs() < 0.05 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.1}")
    }
}
