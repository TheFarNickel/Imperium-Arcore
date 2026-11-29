use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use gtk4::glib;
use gtk4::prelude::*;

use crate::backend::icons::{
    fetch_remote_icon, find_cached_icon, icon_candidates, should_skip_remote_icon,
};
use crate::model::PackageSummary;
use crate::ui::runtime;

thread_local! {
    static ICON_NAME_CACHE: RefCell<HashMap<String, Option<String>>> = RefCell::new(HashMap::new());
}

pub fn resolve_icon_name(pkg_id: &str) -> Option<String> {
    let key = pkg_id.to_lowercase();
    if let Some(cached) = ICON_NAME_CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return cached;
    }
    let display = gtk4::gdk::Display::default()?;
    let theme = gtk4::IconTheme::for_display(&display);
    let mut found = None;
    for candidate in icon_candidates(pkg_id) {
        if theme.has_icon(&candidate) {
            found = Some(candidate);
            break;
        }
    }
    ICON_NAME_CACHE.with(|c| {
        c.borrow_mut().insert(key, found.clone());
    });
    found
}

pub fn has_resolved_icon(pkg: &PackageSummary) -> bool {
    if let Some(ref hint) = pkg.icon_hint {
        if Path::new(hint).is_file() || resolve_icon_name(hint).is_some() {
            return true;
        }
    }
    resolve_icon_name(&pkg.id).is_some() || find_cached_icon(&pkg.id).is_some()
}

pub fn build_package_icon(pkg: &PackageSummary, size: i32) -> gtk4::Widget {
    if let Some(ref hint) = pkg.icon_hint {
        if Path::new(hint).is_file() {
            let img = gtk4::Image::from_file(hint);
            img.set_pixel_size(size);
            img.set_halign(gtk4::Align::Center);
            img.set_valign(gtk4::Align::Center);
            return img.upcast();
        }
        if let Some(icon_name) = resolve_icon_name(hint) {
            let img = gtk4::Image::from_icon_name(&icon_name);
            img.set_pixel_size(size);
            img.set_halign(gtk4::Align::Center);
            img.set_valign(gtk4::Align::Center);
            return img.upcast();
        }
    }

    if let Some(icon_name) = resolve_icon_name(&pkg.id) {
        let img = gtk4::Image::from_icon_name(&icon_name);
        img.set_pixel_size(size);
        img.set_halign(gtk4::Align::Center);
        img.set_valign(gtk4::Align::Center);
        return img.upcast();
    }

    if let Some(cached) = find_cached_icon(&pkg.id) {
        let img = gtk4::Image::from_file(&cached);
        img.set_pixel_size(size);
        img.set_halign(gtk4::Align::Center);
        img.set_valign(gtk4::Align::Center);
        return img.upcast();
    }

    let slot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    slot.set_valign(gtk4::Align::Center);
    slot.set_halign(gtk4::Align::Center);

    let monogram = gtk4::Label::new(Some(&pkg.monogram()));
    monogram.add_css_class(if size >= 48 {
        "pkg-monogram"
    } else {
        "pkg-monogram-sm"
    });
    monogram.set_halign(gtk4::Align::Center);
    monogram.set_valign(gtk4::Align::Center);
    slot.append(&monogram);

    if should_skip_remote_icon(&pkg.id, pkg.icon_hint.as_deref()) {
        return slot.upcast();
    }

    let pkg_id = pkg.id.clone();
    let hint = pkg.icon_hint.clone();
    let slot_weak = slot.downgrade();
    let (tx, rx) = async_channel::bounded(1);
    runtime().spawn(async move {
        if let Some(path) = fetch_remote_icon(&pkg_id, hint.as_deref()).await {
            let _ = tx.send(path).await;
        }
    });

    glib::spawn_future_local(async move {
        if let Ok(path) = rx.recv().await {
            if let Some(container) = slot_weak.upgrade() {
                while let Some(child) = container.first_child() {
                    container.remove(&child);
                }
                let img = gtk4::Image::from_file(&path);
                img.set_pixel_size(size);
                img.set_valign(gtk4::Align::Center);
                container.append(&img);
            }
        }
    });

    slot.upcast()
}
