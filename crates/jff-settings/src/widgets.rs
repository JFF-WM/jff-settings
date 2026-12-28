//! Builds the libadwaita rows from the data in pages.rs and hooks them up to the config.

use crate::pages::{Field, Group, Kind};
use crate::{lists, Ctx};
use adw::prelude::*;
use gtk4 as gtk;
use jff_settings_core::i18n::tr;
use jff_settings_core::{actions, modes, trf, Arg, JffConfig};
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Fired when the row that gates a group changes.
pub type Gate = Rc<dyn Fn(bool)>;

pub fn refs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

// config access

pub(crate) fn read_arg(cfg: &JffConfig, path: &[String], prop: Option<&str>) -> Option<Arg> {
    let p = refs(path);
    match prop {
        Some(key) => cfg.get_prop(&p, key),
        None => cfg.args(&p).into_iter().next(),
    }
}

pub(crate) fn write_arg(cfg: &mut JffConfig, path: &[String], prop: Option<&str>, value: Arg) {
    let p = refs(path);
    match prop {
        Some(key) => cfg.set_prop(&p, key, value),
        None => cfg.set_args(&p, &[value]),
    }
}

pub(crate) fn clear(cfg: &mut JffConfig, path: &[String], prop: Option<&str>) {
    let p = refs(path);
    match prop {
        Some(key) => cfg.remove_prop(&p, key),
        None => cfg.remove(&p),
    }
}

fn read_int(
    cfg: &JffConfig,
    path: &[String],
    prop: Option<&str>,
    positional: bool,
    default: i64,
    block_default: Option<i64>,
) -> i64 {
    let p = refs(path);
    let value = match prop {
        Some(key) => match cfg.get_prop(&p, key) {
            Some(Arg::Int(i)) => Some(i),
            _ => None,
        },
        None if positional => cfg.get_int_or_positional(&p),
        None => cfg.get_int(&p),
    };
    value.unwrap_or_else(|| {
        let parent = &p[..p.len().saturating_sub(1)];
        match block_default {
            Some(b) if !parent.is_empty() && cfg.has(parent) => b,
            _ => default,
        }
    })
}

fn write_int(
    cfg: &mut JffConfig,
    path: &[String],
    prop: Option<&str>,
    positional: bool,
    value: i64,
) {
    let p = refs(path);
    match prop {
        Some(key) => cfg.set_prop(&p, key, Arg::Int(value)),
        None if positional => cfg.set_int_or_positional(&p, value),
        None => cfg.set_int(&p, value),
    }
}

fn off_path<'a>(block: &[&'a str]) -> Vec<&'a str> {
    let mut path = block.to_vec();
    path.push("off");
    path
}

/// A block is on if it exists (or doesn't need to) and has no `off` inside.
fn enable_get(cfg: &JffConfig, block: &[&str], needs_block: bool) -> bool {
    let base = if cfg.has(block) {
        cfg.flag(block, true)
    } else {
        !needs_block
    };
    base && !cfg.flag(&off_path(block), false)
}

fn enable_set(cfg: &mut JffConfig, block: &[&str], needs_block: bool, on: bool) {
    let off = off_path(block);
    if on {
        if needs_block || cfg.has(block) {
            cfg.set_flag(block, true);
        }
        cfg.remove(&off);
    } else if cfg.has(block) || !needs_block {
        cfg.set_flag(&off, true);
    }
}

fn to_hex(c: &gtk::gdk::RGBA) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        byte(c.red()),
        byte(c.green()),
        byte(c.blue()),
        byte(c.alpha())
    )
}

// builders

/// A free text row. Empty text removes the key. It is written as you type, the file is saved
/// a moment after you stop, so there is nothing to confirm.
pub(crate) fn text_row(
    title: &str,
    path: Vec<String>,
    prop: Option<&'static str>,
    ctx: &Ctx,
) -> gtk::Widget {
    text_entry(title, path, prop, ctx).upcast()
}

/// The same row as an `EntryRow`, for callers that want to add to it.
pub(crate) fn text_entry(
    title: &str,
    path: Vec<String>,
    prop: Option<&'static str>,
    ctx: &Ctx,
) -> adw::EntryRow {
    let row = adw::EntryRow::new();
    row.set_title(title);
    let current = read_arg(&ctx.cfg.borrow(), &path, prop);
    row.set_text(current.as_ref().and_then(Arg::as_str).unwrap_or(""));
    let ctx = ctx.clone();
    row.connect_changed(move |r| {
        let text = r.text();
        let mut cfg = ctx.cfg.borrow_mut();
        if text.is_empty() {
            clear(&mut cfg, &path, prop);
        } else {
            write_arg(&mut cfg, &path, prop, Arg::Str(text.to_string()));
        }
        drop(cfg);
        (ctx.changed)();
    });
    row
}

/// `WIDTHxHEIGHT@HZ` as written in the config.
pub(crate) fn parse_mode_value(value: &str) -> Option<modes::Mode> {
    let (size, hz) = value.split_once('@')?;
    let (w, h) = size.split_once('x')?;
    Some(modes::Mode {
        width: w.trim().parse().ok()?,
        height: h.trim().parse().ok()?,
        refresh: hz.trim().parse::<f64>().ok()?.round() as i64,
        preferred: false,
        current: false,
    })
}

/// The mode of the display `root` points at: one drop-down for the resolution (Automatic
/// first) and one for the refresh rates that resolution offers, read from `wlr-randr`. When
/// there is nothing to read (no wlr-randr, display not connected) it is a text entry.
fn mode_row(
    field: &Field,
    root: &[String],
    path: Vec<String>,
    prop: Option<&'static str>,
    ctx: &Ctx,
) -> gtk::Widget {
    let name = match ctx.cfg.borrow().args(&refs(root)).first() {
        Some(Arg::Str(name)) => name.clone(),
        _ => String::new(),
    };
    let mut offered = modes::for_output(&name);
    if offered.is_empty() {
        return text_row(tr("Mode, for example 1920x1080@60"), path, prop, ctx);
    }
    let current = read_arg(&ctx.cfg.borrow(), &path, prop)
        .and_then(|arg| arg.as_str().map(str::to_owned))
        .filter(|value| !value.is_empty());
    let current_mode = current.as_deref().and_then(parse_mode_value);
    // a mode written by hand that the display doesn't offer stays selectable
    if let Some(m) = &current_mode {
        if !offered
            .iter()
            .any(|o| (o.width, o.height, o.refresh) == (m.width, m.height, m.refresh))
        {
            offered.push(m.clone());
            offered.sort_by_key(|o| std::cmp::Reverse((o.width * o.height, o.width, o.refresh)));
        }
    }
    let offered = Rc::new(offered);

    // every resolution once, biggest first (the modes come sorted that way)
    let mut sizes: Vec<(i64, i64)> = Vec::new();
    for m in offered.iter() {
        if !sizes.contains(&(m.width, m.height)) {
            sizes.push((m.width, m.height));
        }
    }
    let sizes = Rc::new(sizes);
    let size_label = {
        let offered = offered.clone();
        move |(w, h): (i64, i64)| {
            let preferred = offered
                .iter()
                .any(|m| m.width == w && m.height == h && m.preferred);
            if preferred {
                trf!("{w} × {h} (Preferred)", w = w, h = h)
            } else {
                format!("{w} × {h}")
            }
        }
    };
    let refreshes_for = {
        let offered = offered.clone();
        move |(w, h): (i64, i64)| -> Vec<i64> {
            let mut rates: Vec<i64> = offered
                .iter()
                .filter(|m| m.width == w && m.height == h)
                .map(|m| m.refresh)
                .collect();
            rates.sort_unstable_by(|a, b| b.cmp(a));
            rates.dedup();
            rates
        }
    };

    let size_names: Vec<String> = std::iter::once(tr("Automatic").to_owned())
        .chain(sizes.iter().map(|s| size_label(*s)))
        .collect();
    let size_refs: Vec<&str> = size_names.iter().map(String::as_str).collect();
    let size_list = gtk::StringList::new(&size_refs);
    let rate_list = gtk::StringList::new(&[]);

    let selected_size = current_mode
        .as_ref()
        .and_then(|m| sizes.iter().position(|s| *s == (m.width, m.height)))
        .map_or(0, |i| i + 1);
    let chosen_rate: Rc<Cell<Option<i64>>> =
        Rc::new(Cell::new(current_mode.as_ref().map(|m| m.refresh)));
    let rate_values: Rc<RefCell<Vec<i64>>> = Rc::new(RefCell::new(Vec::new()));
    let fill_rates = {
        let (rate_list, rate_values) = (rate_list.clone(), rate_values.clone());
        move |rates: Vec<i64>| {
            let labels: Vec<String> = rates.iter().map(|r| format!("{r} Hz")).collect();
            let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            rate_list.splice(0, rate_list.n_items(), &label_refs);
            *rate_values.borrow_mut() = rates;
        }
    };
    if selected_size > 0 {
        fill_rates(refreshes_for(sizes[selected_size - 1]));
    }

    let size_drop = gtk::DropDown::new(Some(size_list), gtk::Expression::NONE);
    size_drop.set_valign(gtk::Align::Center);
    size_drop.set_enable_search(false);
    size_drop.set_selected(selected_size as u32);
    let rate_drop = gtk::DropDown::new(Some(rate_list.clone()), gtk::Expression::NONE);
    rate_drop.set_valign(gtk::Align::Center);
    let initial_rate = current_mode
        .as_ref()
        .and_then(|m| rate_values.borrow().iter().position(|r| *r == m.refresh))
        .unwrap_or(0);
    rate_drop.set_selected(initial_rate as u32);
    rate_drop.set_sensitive(selected_size > 0);

    let row = adw::ActionRow::new();
    titled(&row, field);
    row.add_suffix(&size_drop);
    row.add_suffix(&rate_drop);
    row.set_activatable_widget(Some(&size_drop));

    let silent = Rc::new(Cell::new(false));
    let write = {
        let (ctx, path) = (ctx.clone(), path.clone());
        Rc::new(move |value: Option<String>| {
            let mut cfg = ctx.cfg.borrow_mut();
            match value {
                None => clear(&mut cfg, &path, prop),
                Some(value) => write_arg(&mut cfg, &path, prop, Arg::Str(value)),
            }
            drop(cfg);
            (ctx.changed)();
        })
    };
    {
        let (sizes, rate_drop, chosen_rate, silent, write) = (
            sizes.clone(),
            rate_drop.clone(),
            chosen_rate.clone(),
            silent.clone(),
            write.clone(),
        );
        let refreshes_for = refreshes_for.clone();
        size_drop.connect_selected_notify(move |d| {
            let Some(size) = (d.selected() as usize)
                .checked_sub(1)
                .and_then(|i| sizes.get(i).copied())
            else {
                silent.set(true);
                fill_rates(Vec::new());
                silent.set(false);
                rate_drop.set_sensitive(false);
                write(None);
                return;
            };
            let rates = refreshes_for(size);
            // keep the refresh rate when the new resolution offers it, else the fastest
            let pick = chosen_rate
                .get()
                .and_then(|r| rates.iter().position(|x| *x == r))
                .unwrap_or(0);
            let rate = rates.get(pick).copied().unwrap_or(60);
            silent.set(true);
            fill_rates(rates);
            rate_drop.set_selected(pick as u32);
            silent.set(false);
            rate_drop.set_sensitive(true);
            chosen_rate.set(Some(rate));
            write(Some(format!("{}x{}@{rate}", size.0, size.1)));
        });
    }
    {
        let (sizes, size_drop, rate_values, chosen_rate, silent) = (
            sizes.clone(),
            size_drop.clone(),
            rate_values.clone(),
            chosen_rate.clone(),
            silent.clone(),
        );
        rate_drop.connect_selected_notify(move |d| {
            if silent.get() {
                return;
            }
            let Some(size) = (size_drop.selected() as usize)
                .checked_sub(1)
                .and_then(|i| sizes.get(i).copied())
            else {
                return;
            };
            let Some(rate) = rate_values.borrow().get(d.selected() as usize).copied() else {
                return;
            };
            chosen_rate.set(Some(rate));
            write(Some(format!("{}x{}@{rate}", size.0, size.1)));
        });
    }
    row.upcast()
}

/// Display scale: Default, then the usual percentages.
fn scale_row(field: &Field, path: Vec<String>, ctx: &Ctx) -> gtk::Widget {
    const PRESETS: [f64; 6] = [1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
    let percent = |v: f64| format!("{}%", (v * 100.0).round() as i64);
    let current = ctx.cfg.borrow().get_float(&refs(&path));
    let mut values: Vec<Option<f64>> = vec![None];
    values.extend(PRESETS.iter().map(|p| Some(*p)));
    let mut labels: Vec<String> = vec![tr("Default (100%)").to_owned()];
    labels.extend(PRESETS.iter().map(|p| percent(*p)));
    let selected = match current {
        None => 0,
        Some(v) if (v - 1.0).abs() < 0.001 => 0,
        Some(v) => match PRESETS.iter().position(|p| (p - v).abs() < 0.001) {
            Some(i) => i + 1,
            None => {
                values.push(Some(v));
                labels.push(trf!("{scale} (Custom)", scale = percent(v)));
                values.len() - 1
            }
        },
    };
    let row = adw::ComboRow::new();
    titled(&row, field);
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    row.set_model(Some(&gtk::StringList::new(&label_refs)));
    row.set_selected(selected as u32);
    let ctx = ctx.clone();
    row.connect_selected_notify(move |r| {
        let Some(value) = values.get(r.selected() as usize) else {
            return;
        };
        let mut cfg = ctx.cfg.borrow_mut();
        match value {
            None => cfg.remove(&refs(&path)),
            Some(v) => cfg.set_float(&refs(&path), *v),
        }
        drop(cfg);
        (ctx.changed)();
    });
    row.upcast()
}

/// One PreferencesGroup per group, the caller puts them where they go.
pub fn build_group_widgets(
    groups: &[Group],
    root: &[String],
    ctx: &Ctx,
) -> Vec<adw::PreferencesGroup> {
    let mut out = Vec::new();
    for group in groups {
        let g = adw::PreferencesGroup::new();
        g.set_title(&gtk::glib::markup_escape_text(tr(group.title)));
        if !group.description.is_empty() {
            g.set_description(Some(
                gtk::glib::markup_escape_text(tr(group.description)).as_str(),
            ));
        }
        let gated: Rc<RefCell<Vec<gtk::Widget>>> = Rc::new(RefCell::new(Vec::new()));
        let gate: Option<Gate> = group.gated.then(|| {
            let gated = gated.clone();
            Rc::new(move |on: bool| {
                for widget in gated.borrow().iter() {
                    widget.set_sensitive(on);
                }
            }) as Gate
        });
        let mut initial = true;
        for (i, field) in group.fields.iter().enumerate() {
            let (row, on) = build_row(field, root, ctx, if i == 0 { gate.clone() } else { None });
            g.add(&row);
            if group.gated {
                if i == 0 {
                    initial = on;
                } else {
                    gated.borrow_mut().push(row);
                }
            }
        }
        if !group.fields.is_empty() {
            out.push(g);
        }
        for spec in &group.lists {
            let widget = lists::text_list(spec, ctx);
            out.push(widget.clone());
            if group.gated {
                gated.borrow_mut().push(widget.upcast());
            }
        }
        for widget in gated.borrow().iter() {
            widget.set_sensitive(initial);
        }
    }
    out
}

/// Titles and subtitles are plain text, so no markup parsing.
fn titled(row: &(impl IsA<adw::PreferencesRow> + IsA<adw::ActionRow>), field: &Field) {
    row.set_title(tr(field.title));
    row.set_subtitle(tr(field.subtitle));
    row.set_use_markup(false);
}

/// What jff reads as "take this colour from the wallpaper".
const WALLPAPER: &str = "wallpaper";

fn clear_button(tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name("edit-undo-symbolic");
    button.set_valign(gtk::Align::Center);
    button.add_css_class("flat");
    button.set_tooltip_text(Some(tooltip));
    button
}

/// One row per setting. The bool tells a gated group if the row is on (switch) or above 0 (number).
pub fn build_row(
    field: &Field,
    root: &[String],
    ctx: &Ctx,
    gate: Option<Gate>,
) -> (gtk::Widget, bool) {
    let path: Vec<String> = root
        .iter()
        .cloned()
        .chain(field.path.iter().map(|s| (*s).to_owned()))
        .collect();
    let prop = field.prop;

    match &field.kind {
        Kind::Int {
            min,
            max,
            default,
            block_default,
            optional,
            positional,
        } => {
            let (default, block_default, positional) = (*default, *block_default, *positional);
            let row = adw::SpinRow::with_range(*min as f64, *max as f64, 1.0);
            row.set_numeric(true);
            titled(&row, field);
            let initial = read_int(
                &ctx.cfg.borrow(),
                &path,
                prop,
                positional,
                default,
                block_default,
            );
            row.set_value(initial as f64);
            let silent = Rc::new(Cell::new(false));
            if *optional {
                let button = clear_button(tr("Reset to Default"));
                row.add_suffix(&button);
                let (ctx, path, row, silent) =
                    (ctx.clone(), path.clone(), row.clone(), silent.clone());
                button.connect_clicked(move |_| {
                    clear(&mut ctx.cfg.borrow_mut(), &path, prop);
                    silent.set(true);
                    row.set_value(default as f64);
                    silent.set(false);
                    (ctx.changed)();
                });
            }
            let ctx = ctx.clone();
            row.connect_value_notify(move |r| {
                if silent.get() {
                    return;
                }
                let value = r.value().round() as i64;
                write_int(&mut ctx.cfg.borrow_mut(), &path, prop, positional, value);
                (ctx.changed)();
                if let Some(gate) = &gate {
                    gate(value > 0);
                }
            });
            (row.upcast(), initial > 0)
        }
        Kind::Float {
            min,
            max,
            step,
            digits,
            default,
            optional,
        } => {
            let default = *default;
            let row = adw::SpinRow::with_range(*min, *max, *step);
            row.set_numeric(true);
            titled(&row, field);
            row.set_digits(*digits);
            let current = ctx.cfg.borrow().get_float(&refs(&path)).unwrap_or(default);
            row.set_value(current);
            let silent = Rc::new(Cell::new(false));
            if *optional {
                let button = clear_button(tr("Reset to Default"));
                row.add_suffix(&button);
                let (ctx, path, row, silent) =
                    (ctx.clone(), path.clone(), row.clone(), silent.clone());
                button.connect_clicked(move |_| {
                    clear(&mut ctx.cfg.borrow_mut(), &path, prop);
                    silent.set(true);
                    row.set_value(default);
                    silent.set(false);
                    (ctx.changed)();
                });
            }
            let ctx = ctx.clone();
            row.connect_value_notify(move |r| {
                if silent.get() {
                    return;
                }
                ctx.cfg.borrow_mut().set_float(&refs(&path), r.value());
                (ctx.changed)();
            });
            (row.upcast(), true)
        }
        Kind::Flag { default } => {
            let row = adw::SwitchRow::new();
            titled(&row, field);
            let active = ctx.cfg.borrow().flag(&refs(&path), *default);
            row.set_active(active);
            let ctx = ctx.clone();
            row.connect_active_notify(move |r| {
                ctx.cfg.borrow_mut().set_flag(&refs(&path), r.is_active());
                (ctx.changed)();
                if let Some(gate) = &gate {
                    gate(r.is_active());
                }
            });
            (row.upcast(), active)
        }
        Kind::Presence => {
            let row = adw::SwitchRow::new();
            titled(&row, field);
            row.set_active(ctx.cfg.borrow().has(&refs(&path)));
            let ctx = ctx.clone();
            row.connect_active_notify(move |r| {
                ctx.cfg
                    .borrow_mut()
                    .set_presence(&refs(&path), r.is_active());
                (ctx.changed)();
            });
            (row.upcast(), true)
        }
        Kind::Enable { needs_block } => {
            let needs_block = *needs_block;
            let row = adw::SwitchRow::new();
            titled(&row, field);
            let active = enable_get(&ctx.cfg.borrow(), &refs(&path), needs_block);
            row.set_active(active);
            let ctx = ctx.clone();
            row.connect_active_notify(move |r| {
                enable_set(
                    &mut ctx.cfg.borrow_mut(),
                    &refs(&path),
                    needs_block,
                    r.is_active(),
                );
                (ctx.changed)();
                if let Some(gate) = &gate {
                    gate(r.is_active());
                }
            });
            (row.upcast(), active)
        }
        Kind::Tri { unset } => {
            let row = adw::ComboRow::new();
            titled(&row, field);
            row.set_model(Some(&gtk::StringList::new(&[
                tr(unset),
                tr("Yes"),
                tr("No"),
            ])));
            let selected = {
                let cfg = ctx.cfg.borrow();
                let p = refs(&path);
                let value = match prop {
                    Some(key) => match cfg.get_prop(&p, key) {
                        Some(Arg::Bool(b)) => Some(b),
                        Some(Arg::Str(s)) => Some(matches!(s.as_str(), "true" | "yes")),
                        _ => None,
                    },
                    None => cfg.has(&p).then(|| cfg.flag(&p, true)),
                };
                match value {
                    None => 0,
                    Some(true) => 1,
                    Some(false) => 2,
                }
            };
            row.set_selected(selected);
            let ctx = ctx.clone();
            row.connect_selected_notify(move |r| {
                let mut cfg = ctx.cfg.borrow_mut();
                match (r.selected(), prop) {
                    (0, _) => clear(&mut cfg, &path, prop),
                    (sel, Some(_)) => write_arg(&mut cfg, &path, prop, Arg::Bool(sel == 1)),
                    (sel, None) => cfg.set_flag(&refs(&path), sel == 1),
                }
                drop(cfg);
                (ctx.changed)();
            });
            (row.upcast(), true)
        }
        Kind::Choice { options, default } => {
            let options: &'static [(&'static str, &'static str)] = *options;
            let row = adw::ComboRow::new();
            titled(&row, field);
            let labels: Vec<&str> = options.iter().map(|(_, label)| tr(label)).collect();
            row.set_model(Some(&gtk::StringList::new(&labels)));
            let current = ctx
                .cfg
                .borrow()
                .get_str(&refs(&path))
                .unwrap_or_else(|| (*default).to_owned());
            if let Some(i) = options
                .iter()
                .position(|(value, _)| value.eq_ignore_ascii_case(&current))
            {
                row.set_selected(i as u32);
            }
            let ctx = ctx.clone();
            row.connect_selected_notify(move |r| {
                if let Some((value, _)) = options.get(r.selected() as usize) {
                    ctx.cfg.borrow_mut().set_str(&refs(&path), value);
                    (ctx.changed)();
                }
            });
            (row.upcast(), true)
        }
        Kind::Pick { options, unset } => {
            let options: &'static [(&'static str, &'static str)] = *options;
            let row = adw::ComboRow::new();
            titled(&row, field);
            let mut labels: Vec<&str> = vec![tr(unset)];
            labels.extend(options.iter().map(|(_, label)| tr(label)));
            row.set_model(Some(&gtk::StringList::new(&labels)));
            let selected = ctx
                .cfg
                .borrow()
                .get_str(&refs(&path))
                .and_then(|current| {
                    options
                        .iter()
                        .position(|(value, _)| value.eq_ignore_ascii_case(&current))
                })
                .map_or(0, |i| i as u32 + 1);
            row.set_selected(selected);
            let ctx = ctx.clone();
            row.connect_selected_notify(move |r| {
                let sel = r.selected() as usize;
                let mut cfg = ctx.cfg.borrow_mut();
                match sel.checked_sub(1).and_then(|i| options.get(i)) {
                    Some((value, _)) => cfg.set_str(&refs(&path), value),
                    None => cfg.remove(&refs(&path)),
                }
                drop(cfg);
                (ctx.changed)();
            });
            (row.upcast(), true)
        }
        Kind::Text => (text_row(tr(field.title), path, prop, ctx), true),
        Kind::Words => {
            let row = adw::EntryRow::new();
            row.set_title(tr(field.title));
            if !field.subtitle.is_empty() {
                row.set_tooltip_text(Some(tr(field.subtitle)));
            }
            let words: Vec<String> = ctx
                .cfg
                .borrow()
                .args(&refs(&path))
                .iter()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect();
            row.set_text(&actions::join_words(&words));
            let ctx = ctx.clone();
            row.connect_changed(move |r| {
                let words = actions::split_words(&r.text());
                let mut cfg = ctx.cfg.borrow_mut();
                if words.is_empty() {
                    cfg.remove(&refs(&path));
                } else {
                    let args: Vec<Arg> = words.into_iter().map(Arg::Str).collect();
                    cfg.set_args(&refs(&path), &args);
                }
                drop(cfg);
                (ctx.changed)();
            });
            (row.upcast(), true)
        }
        Kind::Mode => (mode_row(field, root, path, prop, ctx), true),
        Kind::Scale => (scale_row(field, path, ctx), true),
        Kind::Color { default, optional } => {
            let default: &'static str = *default;
            let fallback = || gtk::gdk::RGBA::parse(default).unwrap_or(gtk::gdk::RGBA::BLACK);
            let row = adw::ActionRow::new();
            titled(&row, field);
            let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::new()));
            button.set_valign(gtk::Align::Center);
            let current = ctx.cfg.borrow().get_str(&refs(&path));
            button.set_rgba(
                &current
                    .and_then(|c| gtk::gdk::RGBA::parse(c).ok())
                    .unwrap_or_else(fallback),
            );
            let silent = Rc::new(Cell::new(false));
            if *optional {
                let clear_it = clear_button(tr("Reset to Default"));
                let (ctx, path, button, silent) =
                    (ctx.clone(), path.clone(), button.clone(), silent.clone());
                clear_it.connect_clicked(move |_| {
                    clear(&mut ctx.cfg.borrow_mut(), &path, prop);
                    silent.set(true);
                    button
                        .set_rgba(&gtk::gdk::RGBA::parse(default).unwrap_or(gtk::gdk::RGBA::BLACK));
                    silent.set(false);
                    (ctx.changed)();
                });
                row.add_suffix(&clear_it);
            }
            row.add_suffix(&button);
            let ctx = ctx.clone();
            button.connect_rgba_notify(move |b| {
                if silent.get() {
                    return;
                }
                ctx.cfg
                    .borrow_mut()
                    .set_str(&refs(&path), &to_hex(&b.rgba()));
                (ctx.changed)();
            });
            (row.upcast(), true)
        }
        Kind::WallpaperColor { default } => {
            let row = adw::ActionRow::new();
            titled(&row, field);
            let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::new()));
            button.set_valign(gtk::Align::Center);
            let current = ctx.cfg.borrow().get_str(&refs(&path));
            let taken = current.as_deref() == Some(WALLPAPER);
            button.set_rgba(
                &current
                    .and_then(|c| gtk::gdk::RGBA::parse(c).ok())
                    .or_else(|| gtk::gdk::RGBA::parse(*default).ok())
                    .unwrap_or(gtk::gdk::RGBA::BLACK),
            );
            button.set_sensitive(!taken);
            let toggle = gtk::ToggleButton::with_label(tr("Wallpaper"));
            toggle.set_valign(gtk::Align::Center);
            toggle.set_tooltip_text(Some(tr("Take the color from the wallpaper")));
            toggle.set_active(taken);
            row.add_suffix(&toggle);
            row.add_suffix(&button);
            {
                let (ctx, path) = (ctx.clone(), path.clone());
                button.connect_rgba_notify(move |b| {
                    ctx.cfg
                        .borrow_mut()
                        .set_str(&refs(&path), &to_hex(&b.rgba()));
                    (ctx.changed)();
                });
            }
            let ctx = ctx.clone();
            toggle.connect_toggled(move |t| {
                button.set_sensitive(!t.is_active());
                let value = if t.is_active() {
                    WALLPAPER.to_owned()
                } else {
                    to_hex(&button.rgba())
                };
                ctx.cfg.borrow_mut().set_str(&refs(&path), &value);
                (ctx.changed)();
            });
            (row.upcast(), true)
        }
        Kind::Pair { min, max, default } => {
            let default = *default;
            let row = adw::ActionRow::new();
            titled(&row, field);
            let spin = |value: i64| {
                let s = gtk::SpinButton::with_range(*min as f64, *max as f64, 1.0);
                s.set_width_chars(5);
                s.set_valign(gtk::Align::Center);
                s.set_value(value as f64);
                s
            };
            let (x, y) = match ctx.cfg.borrow().args(&refs(&path)).as_slice() {
                [Arg::Int(x), Arg::Int(y)] => (*x, *y),
                _ => default,
            };
            let (first, second) = (spin(x), spin(y));
            let silent = Rc::new(Cell::new(false));
            let clear_it = clear_button(tr("Reset to Default"));
            {
                let (ctx, path, first, second, silent) = (
                    ctx.clone(),
                    path.clone(),
                    first.clone(),
                    second.clone(),
                    silent.clone(),
                );
                clear_it.connect_clicked(move |_| {
                    ctx.cfg.borrow_mut().remove(&refs(&path));
                    silent.set(true);
                    first.set_value(default.0 as f64);
                    second.set_value(default.1 as f64);
                    silent.set(false);
                    (ctx.changed)();
                });
            }
            row.add_suffix(&clear_it);
            row.add_suffix(&first);
            row.add_suffix(&second);
            let write = {
                let (ctx, first, second) = (ctx.clone(), first.clone(), second.clone());
                Rc::new(move || {
                    if silent.get() {
                        return;
                    }
                    let pair = [
                        Arg::Int(first.value().round() as i64),
                        Arg::Int(second.value().round() as i64),
                    ];
                    ctx.cfg.borrow_mut().set_args(&refs(&path), &pair);
                    (ctx.changed)();
                })
            };
            let w = write.clone();
            first.connect_value_changed(move |_| w());
            second.connect_value_changed(move |_| write());
            (row.upcast(), true)
        }
        Kind::Triple {
            min,
            max,
            step,
            default,
        } => {
            let default = *default;
            let row = adw::ActionRow::new();
            titled(&row, field);
            let spin = |value: f64| {
                let s = gtk::SpinButton::with_range(*min, *max, *step);
                s.set_digits(2);
                s.set_valign(gtk::Align::Center);
                s.set_value(value);
                s
            };
            let current = match ctx.cfg.borrow().args(&refs(&path)).as_slice() {
                [a, b, c] => {
                    let num = |arg: &Arg| match arg {
                        Arg::Float(f) => Some(*f),
                        Arg::Int(i) => Some(*i as f64),
                        _ => None,
                    };
                    match (num(a), num(b), num(c)) {
                        (Some(a), Some(b), Some(c)) => [a, b, c],
                        _ => default,
                    }
                }
                _ => default,
            };
            let spins = [spin(current[0]), spin(current[1]), spin(current[2])];
            let silent = Rc::new(Cell::new(false));
            let clear_it = clear_button(tr("Reset to Default"));
            {
                let (ctx, path, spins, silent) =
                    (ctx.clone(), path.clone(), spins.clone(), silent.clone());
                clear_it.connect_clicked(move |_| {
                    ctx.cfg.borrow_mut().remove(&refs(&path));
                    silent.set(true);
                    for (s, v) in spins.iter().zip(default) {
                        s.set_value(v);
                    }
                    silent.set(false);
                    (ctx.changed)();
                });
            }
            row.add_suffix(&clear_it);
            for s in &spins {
                row.add_suffix(s);
            }
            let write = {
                let (ctx, spins) = (ctx.clone(), spins.clone());
                Rc::new(move || {
                    if silent.get() {
                        return;
                    }
                    let values = spins.each_ref().map(|s| Arg::Float(s.value()));
                    ctx.cfg.borrow_mut().set_args(&refs(&path), &values);
                    (ctx.changed)();
                })
            };
            for s in &spins {
                let w = write.clone();
                s.connect_value_changed(move |_| w());
            }
            (row.upcast(), true)
        }
    }
}
