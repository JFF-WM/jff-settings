//! Lists with a shape of their own: tap-hold keys and layers, touchscreens, container templates.
//! Each one is rebuilt from the config whenever an entry is added or removed, since entries are
//! addressed by position (`key#1`, `touchscreen#0`).

use crate::lists::{empty_state, entry, flat_button, later, trash_button, Dynamic};
use crate::pages;
use crate::widgets::{build_row, refs};
use crate::Ctx;
use adw::prelude::*;
use gtk4 as gtk;
use jff_settings_core::actions::{join_words, split_words};
use jff_settings_core::i18n::tr;
use jff_settings_core::{trf, Arg};
use libadwaita as adw;

type Fill = fn(&Dynamic, &Ctx);

fn esc(text: &str) -> String {
    gtk::glib::markup_escape_text(text).to_string()
}

fn first_str(ctx: &Ctx, path: &[String]) -> String {
    match ctx.cfg.borrow().args(&refs(path)).first() {
        Some(Arg::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Saves, then rebuilds the list once the current handler is done.
fn refill(list: &Dynamic, ctx: &Ctx, fill: Fill) {
    (ctx.changed)();
    let (list, ctx) = (list.clone(), ctx.clone());
    later(move || fill(&list, &ctx));
}

fn remove_row(
    list: &Dynamic,
    ctx: &Ctx,
    path: Vec<String>,
    title: &str,
    fill: Fill,
) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    let remove = trash_button(tr("Remove"));
    {
        let (list, ctx) = (list.clone(), ctx.clone());
        remove.connect_clicked(move |_| {
            ctx.cfg.borrow_mut().remove(&refs(&path));
            refill(&list, &ctx, fill);
        });
    }
    row.add_suffix(&remove);
    row
}

fn add_button(list: &Dynamic, ctx: &Ctx, tooltip: &str, fill: Fill, add: fn(&Ctx)) {
    let button = flat_button("list-add-symbolic", tooltip);
    let (list, ctx) = (list.clone(), ctx.clone());
    let target = list.clone();
    button.connect_clicked(move |_| {
        add(&ctx);
        refill(&list, &ctx, fill);
    });
    target.group.set_header_suffix(Some(&button));
}

/// A row that renames the node's first argument and keeps the expander's title in step.
fn name_row(
    ctx: &Ctx,
    path: Vec<String>,
    title: &str,
    current: &str,
    expander: &adw::ExpanderRow,
    allow_empty: bool,
) -> adw::EntryRow {
    let row = entry(title);
    row.set_text(current);
    let (ctx, expander) = (ctx.clone(), expander.clone());
    row.connect_apply(move |r| {
        let text = r.text().trim().to_owned();
        if text.is_empty() {
            if !allow_empty {
                return;
            }
            ctx.cfg.borrow_mut().set_args(&refs(&path), &[]);
        } else {
            ctx.cfg
                .borrow_mut()
                .set_args(&refs(&path), &[Arg::Str(text.clone())]);
        }
        expander.set_title(&esc(&text));
        (ctx.changed)();
    });
    row
}

// ------------------------------------------------------------------ tap-hold

const TAP_HOLD: [&str; 2] = ["keyboard", "tap-hold"];

/// The groups of `keyboard { tap-hold { } }`: the keys, then the layers they can hold.
pub fn tap_hold_groups(ctx: &Ctx) -> Vec<adw::PreferencesGroup> {
    let keys = Dynamic::new(
        tr("Tap and Hold Keys"),
        tr("A key that does one thing when tapped and another while held, like Caps Lock as Escape and Ctrl. Another key pressed while one waits makes it a hold. Games get every key straight through"),
    );
    add_button(&keys, ctx, tr("Add a Key"), fill_tap_keys, |ctx| {
        let at = ctx
            .cfg
            .borrow_mut()
            .add(&TAP_HOLD, "key", &[Arg::Str("capslock".into())]);
        let name = format!("key#{at}");
        ctx.cfg
            .borrow_mut()
            .set_str(&["keyboard", "tap-hold", name.as_str(), "hold"], "ctrl");
    });
    fill_tap_keys(&keys, ctx);

    let layers = Dynamic::new(
        tr("Tap and Hold Layers"),
        tr("A layer remaps keys while a key holds it, like I J K L as the arrows. A key holds a layer by name"),
    );
    add_button(&layers, ctx, tr("Add a Layer"), fill_tap_layers, |ctx| {
        ctx.cfg
            .borrow_mut()
            .add(&TAP_HOLD, "layer", &[Arg::Str("nav".into())]);
    });
    fill_tap_layers(&layers, ctx);
    vec![keys.group, layers.group]
}

fn fill_tap_keys(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    let count = ctx.cfg.borrow().count(&TAP_HOLD, "key");
    if count == 0 {
        list.push(&empty_state(
            "input-keyboard-symbolic",
            tr("No Tap and Hold Keys"),
            tr("Add a key to make it do two things"),
        ));
        return;
    }
    for i in 0..count {
        let root: Vec<String> = TAP_HOLD
            .iter()
            .map(|s| (*s).to_owned())
            .chain([format!("key#{i}")])
            .collect();
        let key = first_str(ctx, &root);
        let summary = {
            let cfg = ctx.cfg.borrow();
            let get = |name: &str| {
                let path: Vec<&str> = root.iter().map(String::as_str).chain([name]).collect();
                cfg.get_str(&path)
            };
            let tap = get("tap").unwrap_or_else(|| key.clone());
            match (get("hold"), get("hold-layer")) {
                (_, Some(layer)) => trf!("Tap {tap}, hold layer {layer}", tap = tap, layer = layer),
                (Some(hold), None) => trf!("Tap {tap}, hold {hold}", tap = tap, hold = hold),
                (None, None) => tr("Needs a hold key or a hold layer").to_owned(),
            }
        };
        let expander = adw::ExpanderRow::new();
        expander.set_title(&esc(&key));
        expander.set_subtitle(&esc(&summary));
        expander.add_row(&name_row(
            ctx,
            root.clone(),
            tr("Key, like capslock"),
            &key,
            &expander,
            false,
        ));
        for field in pages::tap_hold_key_fields() {
            expander.add_row(&build_row(&field, &root, ctx, None).0);
        }
        expander.add_row(&remove_row(
            list,
            ctx,
            root,
            tr("Remove This Key"),
            fill_tap_keys,
        ));
        list.push(&expander);
    }
}

fn fill_tap_layers(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    let count = ctx.cfg.borrow().count(&TAP_HOLD, "layer");
    if count == 0 {
        list.push(&empty_state(
            "view-list-symbolic",
            tr("No Layers"),
            tr("A layer is a set of keys that become other keys while it is held"),
        ));
        return;
    }
    for i in 0..count {
        let root: Vec<String> = TAP_HOLD
            .iter()
            .map(|s| (*s).to_owned())
            .chain([format!("layer#{i}")])
            .collect();
        let name = first_str(ctx, &root);
        let maps = ctx.cfg.borrow().count(&refs(&root), "map");
        let expander = adw::ExpanderRow::new();
        expander.set_title(&esc(&name));
        expander.set_subtitle(&trf!("{count} remapped keys", count = maps));
        expander.add_row(&name_row(
            ctx,
            root.clone(),
            tr("Layer Name"),
            &name,
            &expander,
            false,
        ));
        for j in 0..maps {
            let map: Vec<String> = root.iter().cloned().chain([format!("map#{j}")]).collect();
            let words: Vec<String> = ctx
                .cfg
                .borrow()
                .args(&refs(&map))
                .iter()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect();
            let row = entry(tr("Key and What It Becomes, like i up"));
            row.set_text(&join_words(&words));
            {
                let (ctx, map) = (ctx.clone(), map.clone());
                row.connect_apply(move |r| {
                    let words = split_words(&r.text());
                    if words.len() != 2 {
                        (ctx.toast)(
                            tr("A remap takes two key names: the key and what it becomes")
                                .to_owned(),
                        );
                        return;
                    }
                    let args: Vec<Arg> = words.into_iter().map(Arg::Str).collect();
                    ctx.cfg.borrow_mut().set_args(&refs(&map), &args);
                    (ctx.changed)();
                });
            }
            let remove = trash_button(tr("Remove"));
            {
                let (list, ctx) = (list.clone(), ctx.clone());
                remove.connect_clicked(move |_| {
                    ctx.cfg.borrow_mut().remove(&refs(&map));
                    refill(&list, &ctx, fill_tap_layers);
                });
            }
            row.add_suffix(&remove);
            expander.add_row(&row);
        }
        let add = entry(tr("Add a Remap, like i up"));
        {
            let (list, ctx, root) = (list.clone(), ctx.clone(), root.clone());
            add.connect_apply(move |r| {
                let words = split_words(&r.text());
                if words.len() != 2 {
                    (ctx.toast)(
                        tr("A remap takes two key names: the key and what it becomes").to_owned(),
                    );
                    return;
                }
                let args: Vec<Arg> = words.into_iter().map(Arg::Str).collect();
                ctx.cfg.borrow_mut().add(&refs(&root), "map", &args);
                refill(&list, &ctx, fill_tap_layers);
            });
        }
        expander.add_row(&add);
        expander.add_row(&remove_row(
            list,
            ctx,
            root,
            tr("Remove This Layer"),
            fill_tap_layers,
        ));
        list.push(&expander);
    }
}

// ------------------------------------------------------------- touchscreens

/// `input { touchscreen { map-to-output } }`: which monitor a touchscreen covers.
pub fn touchscreen_group(ctx: &Ctx) -> adw::PreferencesGroup {
    let list = Dynamic::new(
        tr("Touchscreens"),
        tr("Without a mapping a touchscreen covers the built-in panel, else the first display. One with a name wins over the unnamed one. jff logs the name of every touchscreen at info level"),
    );
    add_button(
        &list,
        ctx,
        tr("Add a Touchscreen"),
        fill_touchscreens,
        |ctx| {
            ctx.cfg.borrow_mut().add(&["input"], "touchscreen", &[]);
        },
    );
    fill_touchscreens(&list, ctx);
    list.group
}

fn fill_touchscreens(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    let count = ctx.cfg.borrow().count(&["input"], "touchscreen");
    if count == 0 {
        list.push(&empty_state(
            "input-touchpad-symbolic",
            tr("No Touchscreen Mapping"),
            tr("Add one to make a touchscreen cover a display of your choice"),
        ));
        return;
    }
    for i in 0..count {
        let root = vec!["input".to_owned(), format!("touchscreen#{i}")];
        let name = first_str(ctx, &root);
        let output = ctx
            .cfg
            .borrow()
            .get_str(&["input", root[1].as_str(), "map-to-output"])
            .unwrap_or_default();
        let expander = adw::ExpanderRow::new();
        expander.set_title(&esc(if name.is_empty() {
            tr("Every Touchscreen")
        } else {
            name.as_str()
        }));
        expander.set_subtitle(&esc(if output.is_empty() {
            tr("No display set")
        } else {
            output.as_str()
        }));

        let device = entry(tr("Device Name, Empty for Every Touchscreen"));
        device.set_text(&name);
        {
            let (ctx, root, expander) = (ctx.clone(), root.clone(), expander.clone());
            device.connect_apply(move |r| {
                let text = r.text().trim().to_owned();
                let args = if text.is_empty() {
                    vec![]
                } else {
                    vec![Arg::Str(text.clone())]
                };
                ctx.cfg.borrow_mut().set_args(&refs(&root), &args);
                expander.set_title(&esc(if text.is_empty() {
                    tr("Every Touchscreen")
                } else {
                    text.as_str()
                }));
                (ctx.changed)();
            });
        }
        expander.add_row(&device);
        for field in pages::touchscreen_fields() {
            expander.add_row(&build_row(&field, &root, ctx, None).0);
        }
        expander.add_row(&remove_row(
            list,
            ctx,
            root,
            tr("Remove This Mapping"),
            fill_touchscreens,
        ));
        list.push(&expander);
    }
}

// ------------------------------------------------------- container templates

/// `container-template "NAME" { run "prog" … }`: a named group of apps that one shortcut starts.
pub fn template_group(ctx: &Ctx) -> adw::PreferencesGroup {
    let list = Dynamic::new(
        tr("Container Templates"),
        tr("A named group of apps. The Spawn Container shortcut starts them and their windows tile together in one container of that name. Pressing it again shows the container instead of starting the apps again"),
    );
    add_button(&list, ctx, tr("Add a Template"), fill_templates, |ctx| {
        let at = ctx
            .cfg
            .borrow_mut()
            .add(&[], "container-template", &[Arg::Str("new".into())]);
        let node = format!("container-template#{at}");
        ctx.cfg
            .borrow_mut()
            .add(&[node.as_str()], "run", &[Arg::Str("alacritty".into())]);
        (ctx.toast)(tr("Template added, set the programs it starts below").to_owned());
    });
    fill_templates(&list, ctx);
    list.group
}

fn fill_templates(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    let count = ctx.cfg.borrow().count(&[], "container-template");
    if count == 0 {
        list.push(&empty_state(
            "view-dual-symbolic",
            tr("No Container Templates"),
            tr("A template starts several apps together in one container"),
        ));
        return;
    }
    for i in 0..count {
        let root = vec![format!("container-template#{i}")];
        let name = first_str(ctx, &root);
        let runs = ctx.cfg.borrow().count(&refs(&root), "run");
        let expander = adw::ExpanderRow::new();
        expander.set_title(&esc(&name));
        expander.set_subtitle(&trf!("{count} apps", count = runs));
        expander.add_row(&name_row(
            ctx,
            root.clone(),
            tr("Container Name"),
            &name,
            &expander,
            false,
        ));

        for j in 0..runs {
            let run: Vec<String> = root.iter().cloned().chain([format!("run#{j}")]).collect();
            let words: Vec<String> = ctx
                .cfg
                .borrow()
                .args(&refs(&run))
                .iter()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect();
            let program = entry(tr("Program and Arguments"));
            program.set_text(&join_words(&words));
            {
                let (ctx, run) = (ctx.clone(), run.clone());
                program.connect_apply(move |r| {
                    let words = split_words(&r.text());
                    if words.is_empty() {
                        (ctx.toast)(tr("A template app needs a program").to_owned());
                        return;
                    }
                    let args: Vec<Arg> = words.into_iter().map(Arg::Str).collect();
                    ctx.cfg.borrow_mut().set_args(&refs(&run), &args);
                    (ctx.changed)();
                });
            }
            let remove = trash_button(tr("Remove"));
            {
                let (list, ctx, run) = (list.clone(), ctx.clone(), run.clone());
                remove.connect_clicked(move |_| {
                    ctx.cfg.borrow_mut().remove(&refs(&run));
                    refill(&list, &ctx, fill_templates);
                });
            }
            program.add_suffix(&remove);
            expander.add_row(&program);

            let app_id = entry(tr("App ID of Its Window, if Not the Program's Name"));
            if let Some(Arg::Str(id)) = ctx.cfg.borrow().get_prop(&refs(&run), "app-id") {
                app_id.set_text(&id);
            }
            {
                let ctx = ctx.clone();
                app_id.connect_apply(move |r| {
                    let text = r.text().trim().to_owned();
                    let mut cfg = ctx.cfg.borrow_mut();
                    if text.is_empty() {
                        cfg.remove_prop(&refs(&run), "app-id");
                    } else {
                        cfg.set_prop(&refs(&run), "app-id", Arg::Str(text));
                    }
                    drop(cfg);
                    (ctx.changed)();
                });
            }
            expander.add_row(&app_id);
        }

        let add = entry(tr("Add a Program and Its Arguments"));
        {
            let (list, ctx, root) = (list.clone(), ctx.clone(), root.clone());
            add.connect_apply(move |r| {
                let words = split_words(&r.text());
                if words.is_empty() {
                    return;
                }
                let args: Vec<Arg> = words.into_iter().map(Arg::Str).collect();
                ctx.cfg.borrow_mut().add(&refs(&root), "run", &args);
                refill(&list, &ctx, fill_templates);
            });
        }
        expander.add_row(&add);
        expander.add_row(&remove_row(
            list,
            ctx,
            root,
            tr("Remove This Template"),
            fill_templates,
        ));
        list.push(&expander);
    }
}
