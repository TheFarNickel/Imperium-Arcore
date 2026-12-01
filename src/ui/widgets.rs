use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::model::{PackageSource, PackageSummary};
use crate::ui::icons::build_package_icon;

pub fn build_source_badge(source: &PackageSource) -> gtk4::Label {
    let badge = gtk4::Label::new(Some(source.label()));
    badge.add_css_class("source-badge");
    badge.add_css_class(match source {
        PackageSource::Official(_) => "badge-official",
        PackageSource::ChaoticAur => "badge-chaotic",
        PackageSource::Aur => "badge-aur",
        PackageSource::Flatpak(_) => "badge-flatpak",
        PackageSource::AppImage => "badge-appimage",
    });
    badge.set_valign(gtk4::Align::Center);
    badge
}

pub fn build_installed_badge() -> gtk4::Label {
    let badge = gtk4::Label::new(Some("Installed"));
    badge.add_css_class("badge-installed");
    badge.set_valign(gtk4::Align::Center);
    badge
}

pub fn build_metadata_tile(label: &str, value: &str) -> gtk4::Box {
    let tile = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    tile.add_css_class("meta-tile");
    tile.set_hexpand(true);

    let lbl = gtk4::Label::new(Some(label));
    lbl.add_css_class("meta-tile-label");
    lbl.set_xalign(0.0);

    let val = gtk4::Label::new(Some(if value.is_empty() { "-" } else { value }));
    val.add_css_class("meta-tile-value");
    val.set_xalign(0.0);
    val.set_ellipsize(gtk4::pango::EllipsizeMode::End);

    tile.append(&lbl);
    tile.append(&val);
    tile
}

pub fn build_hero_banner(
    pkg: &PackageSummary,
    on_inspect: Rc<dyn Fn(PackageSummary)>,
    on_action: Rc<dyn Fn(PackageSummary)>,
) -> gtk4::Box {
    let hero = gtk4::Box::new(gtk4::Orientation::Horizontal, 28);
    hero.set_hexpand(true);

    let icon_frame = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    icon_frame.add_css_class("hero-icon-frame");
    icon_frame.set_size_request(120, 120);
    icon_frame.set_hexpand(false);
    icon_frame.set_vexpand(false);
    icon_frame.set_valign(gtk4::Align::Center);
    icon_frame.set_halign(gtk4::Align::Start);

    let icon_center = gtk4::CenterBox::new();
    icon_center.set_size_request(120, 120);
    icon_center.set_valign(gtk4::Align::Center);
    icon_center.set_halign(gtk4::Align::Center);

    let icon = build_package_icon(pkg, 86);
    icon.set_valign(gtk4::Align::Center);
    icon.set_halign(gtk4::Align::Center);
    icon_center.set_center_widget(Some(&icon));
    icon_frame.append(&icon_center);
    hero.append(&icon_frame);

    let text_col = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    text_col.set_hexpand(true);
    text_col.set_valign(gtk4::Align::Center);

    let title = gtk4::Label::new(Some(&pkg.name));
    title.add_css_class("hero-title");
    title.set_xalign(0.0);
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);

    let desc_text = if pkg.description.is_empty() {
        pkg.id.clone()
    } else {
        pkg.description.clone()
    };
    let subtitle = gtk4::Label::new(Some(&desc_text));
    subtitle.add_css_class("hero-subtitle");
    subtitle.set_xalign(0.0);
    subtitle.set_wrap(true);
    subtitle.set_lines(2);
    subtitle.set_ellipsize(gtk4::pango::EllipsizeMode::End);

    let tag_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let src_tag = gtk4::Label::new(Some(pkg.source.label()));
    src_tag.add_css_class("hero-pill-tag");
    tag_row.append(&src_tag);
    if !pkg.version.is_empty() && !pkg.version.eq_ignore_ascii_case(pkg.source.label()) {
        let ver_tag = gtk4::Label::new(Some(&pkg.version));
        ver_tag.add_css_class("hero-pill-tag");
        tag_row.append(&ver_tag);
    }
    if pkg.installed {
        tag_row.append(&build_installed_badge());
    }

    let action_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    action_row.set_margin_top(6);

    let primary_label = if pkg.installed { "Open" } else { "Install" };
    let primary_btn = gtk4::Button::with_label(primary_label);
    primary_btn.add_css_class("hero-install-btn");
    {
        let pkg_c = pkg.clone();
        primary_btn.connect_clicked(move |_| {
            on_action(pkg_c.clone());
        });
    }

    let details_btn = gtk4::Button::with_label("Details");
    details_btn.add_css_class("subtle-pill-btn");
    {
        let pkg_c = pkg.clone();
        let on_inspect_c = Rc::clone(&on_inspect);
        details_btn.connect_clicked(move |_| {
            on_inspect_c(pkg_c.clone());
        });
    }

    action_row.append(&primary_btn);
    action_row.append(&details_btn);

    text_col.append(&title);
    text_col.append(&subtitle);
    text_col.append(&tag_row);
    text_col.append(&action_row);
    hero.append(&text_col);

    let click = gtk4::GestureClick::new();
    {
        let pkg_c = pkg.clone();
        click.connect_released(move |_, _, _, _| {
            on_inspect(pkg_c.clone());
        });
    }
    icon_frame.add_controller(click);

    hero
}

pub fn build_hero_carousel(
    items: &[PackageSummary],
    on_inspect: Rc<dyn Fn(PackageSummary)>,
    on_action: Rc<dyn Fn(PackageSummary)>,
) -> (gtk4::Box, Option<glib::SourceId>) {
    let container = gtk4::Box::new(gtk4::Orientation::Horizontal, 16);
    container.add_css_class("hero-spotlight");
    container.set_hexpand(true);

    let stack = gtk4::Stack::new();
    stack.set_hexpand(true);
    stack.set_transition_type(gtk4::StackTransitionType::SlideLeftRight);
    stack.set_transition_duration(420);

    let count = items.len();
    for (idx, pkg) in items.iter().enumerate() {
        let slide = build_hero_banner(pkg, Rc::clone(&on_inspect), Rc::clone(&on_action));
        stack.add_named(&slide, Some(&format!("slide-{idx}")));
    }
    if count > 0 {
        stack.set_visible_child_name("slide-0");
    }
    container.append(&stack);

    if count <= 1 {
        return (container, None);
    }

    let current = Rc::new(Cell::new(0usize));

    let nav_col = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    nav_col.set_valign(gtk4::Align::End);
    nav_col.set_halign(gtk4::Align::End);

    let dots_label = gtk4::Label::new(Some(&format_dots(0, count)));
    dots_label.add_css_class("hero-dots");
    dots_label.set_halign(gtk4::Align::End);

    let btn_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    btn_row.set_halign(gtk4::Align::End);

    let prev_btn = gtk4::Button::with_label("‹");
    prev_btn.add_css_class("hero-nav-btn");
    prev_btn.set_tooltip_text(Some("Previous spotlight"));

    let next_btn = gtk4::Button::with_label("›");
    next_btn.add_css_class("hero-nav-btn");
    next_btn.set_tooltip_text(Some("Next spotlight"));

    btn_row.append(&prev_btn);
    btn_row.append(&next_btn);

    nav_col.append(&dots_label);
    nav_col.append(&btn_row);
    container.append(&nav_col);

    let switch_to = {
        let stack_c = stack.clone();
        let dots_c = dots_label.clone();
        let cur_c = Rc::clone(&current);
        Rc::new(move |next_idx: usize, forward: bool| {
            let idx = next_idx % count;
            cur_c.set(idx);
            stack_c.set_transition_type(if forward {
                gtk4::StackTransitionType::SlideLeft
            } else {
                gtk4::StackTransitionType::SlideRight
            });
            stack_c.set_visible_child_name(&format!("slide-{idx}"));
            dots_c.set_text(&format_dots(idx, count));
        })
    };

    {
        let sw = Rc::clone(&switch_to);
        let cur = Rc::clone(&current);
        prev_btn.connect_clicked(move |_| {
            let prev = if cur.get() == 0 {
                count - 1
            } else {
                cur.get() - 1
            };
            sw(prev, false);
        });
    }
    {
        let sw = Rc::clone(&switch_to);
        let cur = Rc::clone(&current);
        next_btn.connect_clicked(move |_| {
            sw((cur.get() + 1) % count, true);
        });
    }

    let stack_weak = stack.downgrade();
    let dots_weak = dots_label.downgrade();
    let cur_timer = Rc::clone(&current);
    let timer_id = glib::timeout_add_local(Duration::from_secs(6), move || {
        let (Some(st), Some(dl)) = (stack_weak.upgrade(), dots_weak.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        if !st.is_mapped() {
            return glib::ControlFlow::Continue;
        }
        let next = (cur_timer.get() + 1) % count;
        cur_timer.set(next);
        st.set_transition_type(gtk4::StackTransitionType::SlideLeft);
        st.set_visible_child_name(&format!("slide-{next}"));
        dl.set_text(&format_dots(next, count));
        glib::ControlFlow::Continue
    });

    (container, Some(timer_id))
}

fn format_dots(active: usize, total: usize) -> String {
    (0..total)
        .map(|i| if i == active { '●' } else { '○' })
        .collect()
}

pub fn build_app_card(
    pkg: &PackageSummary,
    on_inspect: Rc<dyn Fn(PackageSummary)>,
    on_action: Rc<dyn Fn(PackageSummary)>,
) -> gtk4::Box {
    let card = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    card.add_css_class("obsidian-card");
    card.set_size_request(255, 106);
    card.set_hexpand(true);

    let icon = build_package_icon(pkg, 52);
    icon.set_valign(gtk4::Align::Center);
    card.append(&icon);

    let right_col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    right_col.set_hexpand(true);
    right_col.set_valign(gtk4::Align::Center);

    let title = gtk4::Label::new(Some(&pkg.name));
    title.add_css_class("card-title");
    title.set_xalign(0.0);
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title.set_max_width_chars(24);

    let desc_text = if pkg.description.is_empty() {
        pkg.id.clone()
    } else {
        pkg.description.clone()
    };
    let desc = gtk4::Label::new(Some(&desc_text));
    desc.add_css_class("card-desc");
    desc.set_xalign(0.0);
    desc.set_wrap(true);
    desc.set_lines(2);
    desc.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    desc.set_width_chars(16);
    desc.set_max_width_chars(30);

    let bottom_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    bottom_row.set_margin_top(6);

    let badge = build_source_badge(&pkg.source);
    bottom_row.append(&badge);

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    bottom_row.append(&spacer);

    let action_btn = gtk4::Button::with_label(if pkg.installed { "Open" } else { "Get" });
    action_btn.add_css_class("card-action-btn");
    action_btn.set_valign(gtk4::Align::Center);
    {
        let pkg_c = pkg.clone();
        action_btn.connect_clicked(move |btn| {
            if !pkg_c.installed {
                btn.set_label("Queued...");
                btn.set_sensitive(false);
            }
            on_action(pkg_c.clone());
        });
    }
    bottom_row.append(&action_btn);

    right_col.append(&title);
    right_col.append(&desc);
    right_col.append(&bottom_row);
    card.append(&right_col);
    card.set_cursor_from_name(Some("pointer"));

    let click_card = gtk4::GestureClick::new();
    {
        let pkg_c = pkg.clone();
        let card_c = card.clone();
        let btn_c = action_btn.clone();
        click_card.connect_released(move |_, _, x, y| {
            if let Some(picked) = card_c.pick(x, y, gtk4::PickFlags::DEFAULT) {
                if picked == btn_c || picked.is_ancestor(&btn_c) {
                    return;
                }
            }
            on_inspect(pkg_c.clone());
        });
    }
    card.add_controller(click_card);

    card
}

pub fn confirm_simple(
    anchor: &impl IsA<gtk4::Widget>,
    heading: &str,
    body: &str,
    confirm_label: &str,
    on_confirm: Rc<dyn Fn()>,
) {
    let Some(win) = anchor
        .root()
        .and_then(|r| r.downcast::<gtk4::Window>().ok())
    else {
        on_confirm();
        return;
    };

    let dialog = adw::AlertDialog::builder()
        .heading(heading)
        .body(body)
        .build();
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("confirm", confirm_label);
    dialog.set_response_appearance("confirm", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");

    dialog.connect_response(None, move |_, resp| {
        if resp == "confirm" {
            on_confirm();
        }
    });
    dialog.present(Some(&win));
}

pub fn confirm_uninstall_chain(
    anchor: &impl IsA<gtk4::Widget>,
    app_name: String,
    on_toast: Rc<dyn Fn(String)>,
    on_confirm: Rc<dyn Fn()>,
) {
    let Some(win) = anchor
        .root()
        .and_then(|r| r.downcast::<gtk4::Window>().ok())
    else {
        on_toast(format!("Fair, uninstalling {app_name}..."));
        on_confirm();
        return;
    };

    let step1 = adw::AlertDialog::builder()
        .heading("Are you sure to remove?")
        .body(format!("You are about to remove {app_name}."))
        .build();
    step1.add_response("cancel", "Cancel");
    step1.add_response("next", "Yes, remove");
    step1.set_response_appearance("next", adw::ResponseAppearance::Destructive);
    step1.set_default_response(Some("cancel"));
    step1.set_close_response("cancel");

    let win_c = win.clone();
    step1.connect_response(None, move |_, resp| {
        if resp != "next" {
            return;
        }
        let step2 = adw::AlertDialog::builder()
            .heading("ARE YOU SURE?")
            .body(format!("Seriously, do you really want to remove {app_name}?"))
            .build();
        step2.add_response("cancel", "Cancel");
        step2.add_response("next", "YES, I'M SURE");
        step2.set_response_appearance("next", adw::ResponseAppearance::Destructive);
        step2.set_default_response(Some("cancel"));
        step2.set_close_response("cancel");

        let win_c2 = win_c.clone();
        let name2 = app_name.clone();
        let toast2 = Rc::clone(&on_toast);
        let confirm2 = Rc::clone(&on_confirm);
        step2.connect_response(None, move |_, resp2| {
            if resp2 != "next" {
                return;
            }
            let step3 = adw::AlertDialog::builder()
                .heading("THERE'S NO WAY BACK IF YOU UNINSTALL, ARE YOU SURE?")
                .body(format!("Final warning before {name2} gets uninstalled."))
                .build();
            step3.add_response("cancel", "Nevermind");
            step3.add_response("confirm", "DO IT");
            step3.set_response_appearance("confirm", adw::ResponseAppearance::Destructive);
            step3.set_default_response(Some("cancel"));
            step3.set_close_response("cancel");

            let name3 = name2.clone();
            let toast3 = Rc::clone(&toast2);
            let confirm3 = Rc::clone(&confirm2);
            step3.connect_response(None, move |_, resp3| {
                if resp3 == "confirm" {
                    toast3(format!("Fair, uninstalling {name3}..."));
                    confirm3();
                }
            });
            step3.present(Some(&win_c2));
        });
        step2.present(Some(&win_c));
    });

    step1.present(Some(&win));
}
