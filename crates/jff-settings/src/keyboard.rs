//! The keyboard page: layouts, variants, models and options are picked from the lists of the
//! XKB registry instead of typed.
//!
//! jff takes them as the comma-separated strings of `keyboard { xkb { layout "us,br"
//! variant ",abnt2" options "grp:alt_shift_toggle,caps:escape" } }`. Every row here reads and
//! writes those strings, a layout and its variant are the same position in the first two. With
//! no registry on the system the page falls back to text entries.

use crate::extras;
use crate::lists::{empty_state, flat_button, later, trash_button, Dynamic};
use crate::pages::{self, Group};
use crate::rules::{picker_popover, suggestion, Suggestion};
use crate::widgets::build_groups;
use crate::Ctx;
use adw::prelude::*;
use gtk4 as gtk;
use jff_settings_core::xkb::{split_list, Item, OptionGroup, Registry};
use jff_settings_core::JffConfig;
use libadwaita as adw;
use std::cell::Cell;
use std::rc::Rc;

const LAYOUT: [&str; 3] = ["keyboard", "xkb", "layout"];
const VARIANT: [&str; 3] = ["keyboard", "xkb", "variant"];
const OPTIONS: [&str; 3] = ["keyboard", "xkb", "options"];
const MODEL: [&str; 3] = ["keyboard", "xkb", "model"];
const RULES: [&str; 3] = ["keyboard", "xkb", "rules"];

// the config strings

/// (layout, variant) in the order they are switched through.
fn read_layouts(cfg: &JffConfig) -> Vec<(String, String)> {
    let layout = cfg.get_str(&LAYOUT).unwrap_or_default();
    if layout.trim().is_empty() {
        return Vec::new();
    }
    let variants = split_list(&cfg.get_str(&VARIANT).unwrap_or_default());
    split_list(&layout)
        .into_iter()
        .enumerate()
        .map(|(i, l)| (l, variants.get(i).cloned().unwrap_or_default()))
        .collect()
}

fn write_layouts(cfg: &mut JffConfig, entries: &[(String, String)]) {
    if entries.is_empty() {
        cfg.remove(&LAYOUT);
        cfg.remove(&VARIANT);
        return;
    }
    let layouts: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
    cfg.set_str(&LAYOUT, &layouts.join(","));
    if entries.iter().any(|e| !e.1.is_empty()) {
        let variants: Vec<&str> = entries.iter().map(|e| e.1.as_str()).collect();
        cfg.set_str(&VARIANT, &variants.join(","));
    } else {
        cfg.remove(&VARIANT);
    }
}

fn read_options(cfg: &JffConfig) -> Vec<String> {
    split_list(&cfg.get_str(&OPTIONS).unwrap_or_default())
        .into_iter()
        .filter(|o| !o.is_empty())
        .collect()
}

fn write_options(cfg: &mut JffConfig, options: &[String]) {
    if options.is_empty() {
        cfg.remove(&OPTIONS);
    } else {
        cfg.set_str(&OPTIONS, &options.join(","));
    }
}

fn label_of(item: &Item) -> &str {
    if item.description.is_empty() {
        &item.name
    } else {
        &item.description
    }
}

// the page

struct State {
    ctx: Ctx,
    reg: Rc<Registry>,
    list: Dynamic,
}

pub fn page(groups: &[Group], base: &Ctx) -> gtk::Widget {
    let rules = base.cfg.borrow().get_str(&RULES).unwrap_or_default();
    let Some(reg) = Registry::load(&rules) else {
        // nothing to offer lists from: the names are typed
        let page = adw::PreferencesPage::new();
        build_groups(&page, &pages::keyboard_text_fallback(), &[], base);
        build_groups(&page, groups, &[], base);
        for group in extras::tap_hold_groups(base) {
            page.add(&group);
        }
        return page.upcast();
    };
    let reg = Rc::new(reg);

    // an edit anywhere on the page also re-checks the hint about switching layouts
    let hint = adw::ActionRow::new();
    hint.set_use_markup(false);
    hint.set_title("No Way to Switch Layouts");
    hint.set_subtitle(
        "Show the options below and pick a shortcut under Switching to Another Layout, like Alt+Shift",
    );
    hint.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    hint.add_css_class("error");
    hint.set_visible(false);
    let ctx = Ctx {
        cfg: base.cfg.clone(),
        toast: base.toast.clone(),
        changed: {
            let (changed, cfg, hint) = (base.changed.clone(), base.cfg.clone(), hint.clone());
            Rc::new(move || {
                changed();
                update_hint(&hint, &cfg.borrow());
            })
        },
    };

    let page = adw::PreferencesPage::new();

    // layouts
    let list = Dynamic::new(
        "Layouts",
        "The first one is used at startup. With more than one, a shortcut from the options switches between them",
    );
    list.group.add(&hint);
    let state = Rc::new(State {
        ctx: ctx.clone(),
        reg: reg.clone(),
        list,
    });
    {
        let st = state.clone();
        let add = gtk::MenuButton::new();
        add.set_icon_name("list-add-symbolic");
        add.set_tooltip_text(Some("Add a Layout"));
        add.set_valign(gtk::Align::Center);
        add.add_css_class("flat");
        let reg = reg.clone();
        add.set_popover(Some(&picker_popover(
            "The system has no layouts to list",
            Rc::new(move || layout_suggestions(&reg)),
            Rc::new(move |value: &str| {
                let value = value.to_owned();
                edit(&st, move |entries| entries.push((value, String::new())));
            }),
        )));
        state.list.group.set_header_suffix(Some(&add));
    }
    page.add(&state.list.group);
    fill_layouts(&state);

    // options
    page.add(&options_group(&ctx, &reg));

    // typing, hotkeys, rules file
    build_groups(&page, groups, &[], &ctx);
    for group in extras::tap_hold_groups(&ctx) {
        page.add(&group);
    }

    // model
    let hardware = adw::PreferencesGroup::new();
    hardware.set_title("Keyboard Model");
    hardware.set_description(Some(
        "Only matters for a keyboard with keys the generic model doesn't know",
    ));
    hardware.add(&model_row(&ctx, &reg));
    page.add(&hardware);

    update_hint(&hint, &base.cfg.borrow());
    page.upcast()
}

fn update_hint(hint: &adw::ActionRow, cfg: &JffConfig) {
    let many = read_layouts(cfg).len() > 1;
    let switch = read_options(cfg).iter().any(|o| o.starts_with("grp:"));
    hint.set_visible(many && !switch);
}

// layouts

fn layout_suggestions(reg: &Registry) -> Vec<Suggestion> {
    reg.layouts
        .iter()
        .map(|l| suggestion(&l.item.name, label_of(&l.item), &l.item.name))
        .collect()
}

fn variant_suggestions(reg: &Registry, layout: &str) -> Vec<Suggestion> {
    let mut out = vec![suggestion("", "Default", "The layout as it comes")];
    if let Some(l) = reg.layout(layout) {
        out.extend(
            l.variants
                .iter()
                .map(|v| suggestion(&v.name, label_of(v), &v.name)),
        );
    }
    out
}

/// Changes the list of layouts, writes it and draws the rows again.
fn edit(st: &Rc<State>, change: impl FnOnce(&mut Vec<(String, String)>)) {
    let mut entries = read_layouts(&st.ctx.cfg.borrow());
    change(&mut entries);
    write_layouts(&mut st.ctx.cfg.borrow_mut(), &entries);
    (st.ctx.changed)();
    // the button that was pressed is part of what gets drawn again
    let st = st.clone();
    later(move || fill_layouts(&st));
}

fn fill_layouts(st: &Rc<State>) {
    st.list.clear();
    let entries = read_layouts(&st.ctx.cfg.borrow());
    if entries.is_empty() {
        st.list.push(&empty_state(
            "input-keyboard-symbolic",
            "Using the Default Layout",
            "jff picks the layout itself. Add one with the plus button to choose",
        ));
        return;
    }
    let count = entries.len();
    for (i, (layout, variant)) in entries.iter().enumerate() {
        st.list.push(&layout_row(st, i, count, layout, variant));
    }
}

fn layout_row(
    st: &Rc<State>,
    index: usize,
    count: usize,
    layout: &str,
    variant: &str,
) -> adw::ActionRow {
    let reg = &st.reg;
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(&reg.layout_label(layout));
    row.set_subtitle(&if variant.is_empty() {
        layout.to_owned()
    } else {
        format!(
            "{} · {layout}, {variant}",
            reg.variant_label(layout, variant)
        )
    });
    let number = gtk::Label::new(Some(&(index + 1).to_string()));
    number.add_css_class("dim-label");
    number.add_css_class("numeric");
    row.add_prefix(&number);

    // another layout
    let change = gtk::MenuButton::new();
    change.set_icon_name("document-edit-symbolic");
    change.set_tooltip_text(Some("Change Layout"));
    change.set_valign(gtk::Align::Center);
    change.add_css_class("flat");
    {
        let (st, reg) = (st.clone(), reg.clone());
        change.set_popover(Some(&picker_popover(
            "The system has no layouts to list",
            Rc::new({
                let reg = reg.clone();
                move || layout_suggestions(&reg)
            }),
            Rc::new(move |value: &str| {
                let value = value.to_owned();
                let reg = reg.clone();
                edit(&st, move |entries| {
                    if let Some(entry) = entries.get_mut(index) {
                        // a variant belongs to its layout
                        let keeps = reg
                            .layout(&value)
                            .is_some_and(|l| l.variants.iter().any(|v| v.name == entry.1));
                        if !keeps {
                            entry.1.clear();
                        }
                        entry.0 = value;
                    }
                });
            }),
        )));
    }
    row.add_suffix(&change);

    // its variant
    let variants = reg.layout(layout).is_some_and(|l| !l.variants.is_empty());
    let variant_button = gtk::MenuButton::new();
    variant_button.set_label(if variant.is_empty() {
        "Default"
    } else {
        variant
    });
    variant_button.set_tooltip_text(Some("Variant of This Layout"));
    variant_button.set_valign(gtk::Align::Center);
    variant_button.set_sensitive(variants);
    {
        let (st, reg, layout) = (st.clone(), reg.clone(), layout.to_owned());
        variant_button.set_popover(Some(&picker_popover(
            "This layout has no variants",
            {
                let (reg, layout) = (reg.clone(), layout.clone());
                Rc::new(move || variant_suggestions(&reg, &layout))
            },
            Rc::new(move |value: &str| {
                let value = value.to_owned();
                edit(&st, move |entries| {
                    if let Some(entry) = entries.get_mut(index) {
                        entry.1 = value;
                    }
                });
            }),
        )));
    }
    row.add_suffix(&variant_button);

    let up = flat_button("go-up-symbolic", "Move Up");
    let down = flat_button("go-down-symbolic", "Move Down");
    let remove = trash_button("Remove This Layout");
    up.set_sensitive(index > 0);
    down.set_sensitive(index + 1 < count);
    {
        let st = st.clone();
        up.connect_clicked(move |_| edit(&st, move |entries| entries.swap(index, index - 1)));
    }
    {
        let st = st.clone();
        down.connect_clicked(move |_| edit(&st, move |entries| entries.swap(index, index + 1)));
    }
    {
        let st = st.clone();
        remove.connect_clicked(move |_| {
            edit(&st, move |entries| {
                if index < entries.len() {
                    entries.remove(index);
                }
            });
        });
    }
    row.add_suffix(&up);
    row.add_suffix(&down);
    row.add_suffix(&remove);
    row
}

// options

fn selected_in(cfg: &JffConfig, group: &OptionGroup) -> Vec<String> {
    read_options(cfg)
        .into_iter()
        .filter(|o| group.options.iter().any(|g| g.name == *o))
        .collect()
}

fn summary(cfg: &JffConfig, reg: &Registry, group: &OptionGroup) -> String {
    let chosen = selected_in(cfg, group);
    if chosen.is_empty() {
        "Default".to_owned()
    } else {
        chosen
            .iter()
            .map(|o| reg.option_label(o))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn options_group(ctx: &Ctx, reg: &Rc<Registry>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("Options");
    group.set_description(Some(
        "Extra behavior, like Caps Lock as Escape or a shortcut to switch layouts. Show them, then open a section to pick",
    ));

    // There are dozens of sections, so they stay folded away until asked for. The button says
    // how many options are set, so nothing is hidden for good.
    let toggle = gtk::ToggleButton::new();
    toggle.add_css_class("flat");
    toggle.set_valign(gtk::Align::Center);
    let content = adw::ButtonContent::new();
    toggle.set_child(Some(&content));
    group.set_header_suffix(Some(&toggle));
    let refresh = {
        let (toggle, content, cfg) = (toggle.clone(), content.clone(), ctx.cfg.clone());
        Rc::new(move || {
            let shown = toggle.is_active();
            let set = read_options(&cfg.borrow()).len();
            let verb = if shown {
                "Hide Options"
            } else {
                "Show Options"
            };
            content.set_label(&if set == 0 {
                verb.to_owned()
            } else {
                format!("{verb} ({set} set)")
            });
            content.set_icon_name(if shown {
                "pan-up-symbolic"
            } else {
                "pan-down-symbolic"
            });
        })
    };
    // an edit in a section changes the count
    let ctx = Ctx {
        cfg: ctx.cfg.clone(),
        toast: ctx.toast.clone(),
        changed: {
            let (inner, refresh) = (ctx.changed.clone(), refresh.clone());
            Rc::new(move || {
                inner();
                refresh();
            })
        },
    };

    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Search the Options"));
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");
    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    body.append(&search);
    body.append(&list);
    let revealer = gtk::Revealer::new();
    revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    revealer.set_child(Some(&body));
    group.add(&revealer);
    {
        let (revealer, refresh) = (revealer.clone(), refresh.clone());
        toggle.connect_toggled(move |toggle| {
            revealer.set_reveal_child(toggle.is_active());
            refresh();
        });
    }
    refresh();

    let mut rows: Vec<(adw::ExpanderRow, String)> = Vec::new();
    for (gi, g) in reg.groups.iter().enumerate() {
        let row = option_group_row(&ctx, reg, gi);
        let mut haystack = format!("{} {}", g.item.name, g.item.description);
        for option in &g.options {
            haystack.push(' ');
            haystack.push_str(&option.name);
            haystack.push(' ');
            haystack.push_str(&option.description);
        }
        list.append(&row);
        rows.push((row, haystack.to_lowercase()));
    }
    search.connect_search_changed(move |entry| {
        let query = entry.text().to_lowercase();
        let query = query.trim();
        for (row, haystack) in &rows {
            row.set_visible(query.is_empty() || haystack.contains(query));
        }
    });
    group
}

/// One section of the options. Its rows are made when it is first opened: there are hundreds
/// of options, and most sections are never looked at.
fn option_group_row(ctx: &Ctx, reg: &Rc<Registry>, index: usize) -> adw::ExpanderRow {
    let g = &reg.groups[index];
    let row = adw::ExpanderRow::new();
    row.set_use_markup(false);
    row.set_title(label_of(&g.item));
    row.set_subtitle(&summary(&ctx.cfg.borrow(), reg, g));
    let filled = Rc::new(Cell::new(false));
    let (ctx, reg) = (ctx.clone(), reg.clone());
    row.connect_expanded_notify(move |row| {
        if row.is_expanded() && !filled.get() {
            filled.set(true);
            fill_option_group(row, &ctx, &reg, index);
        }
    });
    row
}

fn fill_option_group(row: &adw::ExpanderRow, ctx: &Ctx, reg: &Rc<Registry>, index: usize) {
    let g = &reg.groups[index];
    let exclusive = !g.multiple;
    let names: Rc<Vec<String>> = Rc::new(g.options.iter().map(|o| o.name.clone()).collect());
    let chosen = selected_in(&ctx.cfg.borrow(), g);

    // an exclusive section is a set of radio buttons with "Default" first
    let mut entries: Vec<(String, String, String)> = Vec::new();
    if exclusive {
        entries.push((
            String::new(),
            "Default".to_owned(),
            "Leaves this alone".to_owned(),
        ));
    }
    entries.extend(
        g.options
            .iter()
            .map(|o| (o.name.clone(), label_of(o).to_owned(), o.name.clone())),
    );

    let mut leader: Option<gtk::CheckButton> = None;
    for (name, title, subtitle) in entries {
        let check = gtk::CheckButton::new();
        check.set_valign(gtk::Align::Center);
        match &leader {
            Some(first) if exclusive => check.set_group(Some(first)),
            None => leader = Some(check.clone()),
            _ => {}
        }
        check.set_active(if name.is_empty() {
            chosen.is_empty()
        } else {
            chosen.contains(&name)
        });
        let option_row = adw::ActionRow::new();
        option_row.set_use_markup(false);
        option_row.set_title(&title);
        option_row.set_subtitle(&subtitle);
        option_row.add_prefix(&check);
        option_row.set_activatable_widget(Some(&check));
        {
            let (ctx, reg, names, expander) =
                (ctx.clone(), reg.clone(), names.clone(), row.clone());
            check.connect_toggled(move |button| {
                // a radio button also fires for the one it switches off
                if exclusive && !button.is_active() {
                    return;
                }
                let mut options = read_options(&ctx.cfg.borrow());
                if exclusive {
                    options.retain(|o| !names.contains(o));
                } else {
                    options.retain(|o| *o != name);
                }
                if button.is_active() && !name.is_empty() {
                    options.push(name.clone());
                }
                write_options(&mut ctx.cfg.borrow_mut(), &options);
                (ctx.changed)();
                expander.set_subtitle(&summary(&ctx.cfg.borrow(), &reg, &reg.groups[index]));
            });
        }
        row.add_row(&option_row);
    }
}

// model

fn model_row(ctx: &Ctx, reg: &Rc<Registry>) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title("Model");
    let describe = {
        let reg = reg.clone();
        move |cfg: &JffConfig| match cfg.get_str(&MODEL).filter(|m| !m.is_empty()) {
            None => "Default".to_owned(),
            Some(name) => reg
                .models
                .iter()
                .find(|m| m.name == name)
                .map_or(name.clone(), |m| format!("{} ({name})", label_of(m))),
        }
    };
    row.set_subtitle(&describe(&ctx.cfg.borrow()));

    let button = gtk::MenuButton::new();
    button.set_icon_name("document-edit-symbolic");
    button.set_tooltip_text(Some("Change the Model"));
    button.set_valign(gtk::Align::Center);
    button.add_css_class("flat");
    let source: Rc<dyn Fn() -> Vec<Suggestion>> = {
        let reg = reg.clone();
        Rc::new(move || {
            let mut out = vec![suggestion("", "Default", "Whatever jff uses without one")];
            out.extend(
                reg.models
                    .iter()
                    .map(|m| suggestion(&m.name, label_of(m), &m.name)),
            );
            out
        })
    };
    let (ctx, target) = (ctx.clone(), row.clone());
    button.set_popover(Some(&picker_popover(
        "The system has no keyboard models to list",
        source,
        Rc::new(move |value: &str| {
            {
                let mut cfg = ctx.cfg.borrow_mut();
                if value.is_empty() {
                    cfg.remove(&MODEL);
                } else {
                    cfg.set_str(&MODEL, value);
                }
            }
            (ctx.changed)();
            target.set_subtitle(&describe(&ctx.cfg.borrow()));
        }),
    )));
    row.add_suffix(&button);
    row
}
