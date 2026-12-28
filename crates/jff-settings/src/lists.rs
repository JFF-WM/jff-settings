//! The parts of the config that are lists: text lines, displays, window rules, shortcuts.
//! A list gets rebuilt from the config whenever an entry is added, removed or moved, since
//! entries are addressed by position (`window-rule#2`, `*#5`).

use crate::pages::{self, TextList};
use crate::widgets::{build_row, refs};
use crate::Ctx;
use adw::prelude::*;
use gtk4 as gtk;
use jff_settings_core::actions::{self, ArgKind, ACTIONS};
use jff_settings_core::i18n::tr;
use jff_settings_core::ipc::{self, LayerNamespace};
use jff_settings_core::{trf, Arg};
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;

pub(crate) fn flat_button(icon: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_valign(gtk::Align::Center);
    button.add_css_class("flat");
    button.set_tooltip_text(Some(tooltip));
    button
}

pub(crate) fn trash_button(tooltip: &str) -> gtk::Button {
    flat_button("user-trash-symbolic", tooltip)
}

pub(crate) fn entry(title: &str) -> adw::EntryRow {
    let row = adw::EntryRow::new();
    row.set_title(title);
    row.set_show_apply_button(true);
    row
}

pub(crate) fn empty_state(icon: &str, title: &str, description: &str) -> adw::StatusPage {
    let status = adw::StatusPage::builder()
        .icon_name(icon)
        .title(title)
        .description(description)
        .build();
    status.add_css_class("compact");
    status
}

/// A group whose contents get thrown away and rebuilt. It remembers what it added so
/// `clear` can take it all out again.
#[derive(Clone)]
pub(crate) struct Dynamic {
    pub(crate) group: adw::PreferencesGroup,
    items: Rc<RefCell<Vec<gtk::Widget>>>,
}

impl Dynamic {
    pub(crate) fn new(title: &str, description: &str) -> Self {
        let group = adw::PreferencesGroup::new();
        group.set_title(&gtk::glib::markup_escape_text(title));
        if !description.is_empty() {
            group.set_description(Some(gtk::glib::markup_escape_text(description).as_str()));
        }
        Self {
            group,
            items: Rc::default(),
        }
    }

    pub(crate) fn push(&self, widget: &impl IsA<gtk::Widget>) {
        self.group.add(widget);
        self.items.borrow_mut().push(widget.clone().upcast());
    }

    pub(crate) fn clear(&self) {
        for item in self.items.borrow_mut().drain(..) {
            self.group.remove(&item);
        }
    }
}

/// Rebuild once the current signal handler is done. Removing the row that is still
/// running its own handler isn't safe.
pub(crate) fn later(f: impl FnOnce() + 'static) {
    gtk::glib::idle_add_local_once(f);
}

// text lists

/// A group of lines, each one editable and removable, with a row at the end to add one.
pub fn text_list(spec: &TextList, ctx: &Ctx) -> adw::PreferencesGroup {
    let list = Dynamic::new(tr(spec.title), tr(spec.description));
    fill_text_list(&list, spec, ctx);
    list.group
}

fn fill_text_list(list: &Dynamic, spec: &TextList, ctx: &Ctx) {
    if spec.layers {
        return fill_layer_list(list, spec, ctx);
    }
    list.clear();
    let rebuild = {
        let (list, spec, ctx) = (list.clone(), spec.clone(), ctx.clone());
        move || {
            let (list, spec, ctx) = (list.clone(), spec.clone(), ctx.clone());
            later(move || fill_text_list(&list, &spec, &ctx));
        }
    };
    let to_args = {
        let (words, numbers) = (spec.words, spec.numbers);
        move |text: &str| -> Vec<Arg> {
            if words {
                actions::split_words(text)
                    .into_iter()
                    .map(|w| match w.parse::<i64>() {
                        Ok(n) if numbers => Arg::Int(n),
                        _ => Arg::Str(w),
                    })
                    .collect()
            } else {
                vec![Arg::Str(text.trim().to_owned())]
            }
        }
    };
    let count = ctx.cfg.borrow().count(spec.parent, spec.name);
    for i in 0..count {
        let path: Vec<String> = spec
            .parent
            .iter()
            .map(|s| (*s).to_owned())
            .chain([format!("{}#{i}", spec.name)])
            .collect();
        let current = ctx.cfg.borrow().args(&refs(&path));
        let text = if spec.words {
            let strings: Vec<String> = current
                .iter()
                .filter_map(|a| match a {
                    Arg::Str(s) => Some(s.clone()),
                    Arg::Int(n) if spec.numbers => Some(n.to_string()),
                    _ => None,
                })
                .collect();
            actions::join_words(&strings)
        } else {
            current
                .first()
                .and_then(Arg::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let row = entry(tr(spec.item));
        row.set_text(&text);
        {
            let (ctx, path, rebuild, to_args) =
                (ctx.clone(), path.clone(), rebuild.clone(), to_args.clone());
            row.connect_apply(move |r| {
                let text = r.text();
                if text.trim().is_empty() {
                    ctx.cfg.borrow_mut().remove(&refs(&path));
                    rebuild();
                } else {
                    ctx.cfg.borrow_mut().set_args(&refs(&path), &to_args(&text));
                }
                (ctx.changed)();
            });
        }
        let remove = trash_button(tr("Remove"));
        {
            let (ctx, path, rebuild) = (ctx.clone(), path.clone(), rebuild.clone());
            remove.connect_clicked(move |_| {
                ctx.cfg.borrow_mut().remove(&refs(&path));
                (ctx.changed)();
                rebuild();
            });
        }
        row.add_suffix(&remove);
        list.push(&row);
    }
    let add = entry(tr(spec.add));
    {
        let (ctx, spec, rebuild, to_args) =
            (ctx.clone(), spec.clone(), rebuild.clone(), to_args.clone());
        add.connect_apply(move |r| {
            let text = r.text();
            if text.trim().is_empty() {
                return;
            }
            ctx.cfg
                .borrow_mut()
                .add(spec.parent, spec.name, &to_args(&text));
            r.set_text("");
            (ctx.changed)();
            rebuild();
        });
    }
    list.push(&add);
}

/// How a panel shows in a combo: its namespace, then the layer and displays it is on.
fn layer_label(layer: &LayerNamespace) -> String {
    let mut where_ = Vec::new();
    if !layer.layer.is_empty() {
        where_.push(layer.layer.clone());
    }
    where_.extend(layer.outputs.iter().cloned());
    if where_.is_empty() {
        layer.namespace.clone()
    } else {
        format!("{} ({})", layer.namespace, where_.join(", "))
    }
}

/// A list of panel namespaces. Each line is a combo of the panels jff has right now (a name
/// that isn't running is kept, marked), and the last row is a combo that adds one.
fn fill_layer_list(list: &Dynamic, spec: &TextList, ctx: &Ctx) {
    list.clear();
    let rebuild = {
        let (list, spec, ctx) = (list.clone(), spec.clone(), ctx.clone());
        move || {
            let (list, spec, ctx) = (list.clone(), spec.clone(), ctx.clone());
            later(move || fill_text_list(&list, &spec, &ctx));
        }
    };
    let available = ipc::layer_namespaces(&ipc::layers());
    let count = ctx.cfg.borrow().count(spec.parent, spec.name);
    let path_of = |i: usize| -> Vec<String> {
        spec.parent
            .iter()
            .map(|s| (*s).to_owned())
            .chain([format!("{}#{i}", spec.name)])
            .collect()
    };
    let used: Vec<String> = (0..count)
        .map(|i| {
            ctx.cfg
                .borrow()
                .args(&refs(&path_of(i)))
                .first()
                .and_then(Arg::as_str)
                .unwrap_or("")
                .to_owned()
        })
        .collect();

    for (i, value) in used.iter().enumerate() {
        let path = path_of(i);
        let mut items: Vec<(String, String)> = available
            .iter()
            .map(|l| (l.namespace.clone(), layer_label(l)))
            .collect();
        let selected = match items.iter().position(|(v, _)| v == value) {
            Some(at) => at,
            None => {
                items.push((value.clone(), trf!("{value} (not running)", value = value)));
                items.len() - 1
            }
        };
        let row = adw::ComboRow::new();
        row.set_use_markup(false);
        row.set_title(tr(spec.item));
        let labels: Vec<&str> = items.iter().map(|(_, label)| label.as_str()).collect();
        row.set_model(Some(&gtk::StringList::new(&labels)));
        row.set_selected(selected as u32);
        {
            let (ctx, path) = (ctx.clone(), path.clone());
            row.connect_selected_notify(move |r| {
                let Some((namespace, _)) = items.get(r.selected() as usize) else {
                    return;
                };
                ctx.cfg
                    .borrow_mut()
                    .set_args(&refs(&path), &[Arg::Str(namespace.clone())]);
                (ctx.changed)();
            });
        }
        let remove = trash_button(tr("Remove"));
        {
            let (ctx, path, rebuild) = (ctx.clone(), path.clone(), rebuild.clone());
            remove.connect_clicked(move |_| {
                ctx.cfg.borrow_mut().remove(&refs(&path));
                (ctx.changed)();
                rebuild();
            });
        }
        row.add_suffix(&remove);
        list.push(&row);
    }

    // the panels that are not in the list yet
    let candidates: Vec<&LayerNamespace> = available
        .iter()
        .filter(|l| !used.contains(&l.namespace))
        .collect();
    let add = adw::ComboRow::new();
    add.set_use_markup(false);
    add.set_title(tr(spec.add));
    let mut labels = vec![tr("Choose a Panel").to_owned()];
    labels.extend(candidates.iter().map(|l| layer_label(l)));
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    add.set_model(Some(&gtk::StringList::new(&label_refs)));
    add.set_selected(0);
    if candidates.is_empty() {
        add.set_subtitle(if available.is_empty() {
            tr("jff didn't report any panels. Is jff running?")
        } else {
            tr("Every panel that is open is in the list")
        });
        add.set_sensitive(false);
    }
    {
        let names: Vec<String> = candidates.iter().map(|l| l.namespace.clone()).collect();
        let (ctx, spec, rebuild) = (ctx.clone(), spec.clone(), rebuild.clone());
        add.connect_selected_notify(move |r| {
            // 0 is the "Choose a Panel" line
            let Some(namespace) = (r.selected() as usize)
                .checked_sub(1)
                .and_then(|at| names.get(at))
            else {
                return;
            };
            ctx.cfg
                .borrow_mut()
                .add(spec.parent, spec.name, &[Arg::Str(namespace.clone())]);
            (ctx.changed)();
            rebuild();
        });
    }
    list.push(&add);
}

// mouse and touchpad

pub fn device_groups(ctx: &Ctx) -> Vec<adw::PreferencesGroup> {
    let list = Dynamic::new(
        tr("Single Devices"),
        tr("A device here wins over the touchpad and mouse settings. jff logs the name of every pointer device at info level when it appears"),
    );

    let add_group = adw::PreferencesGroup::new();
    let add = entry(tr("Device Name, for example Logitech G502"));
    {
        let (ctx, list) = (ctx.clone(), list.clone());
        add.connect_apply(move |r| {
            let name = r.text().trim().to_owned();
            if name.is_empty() {
                return;
            }
            ctx.cfg
                .borrow_mut()
                .add(&["input"], "device", &[Arg::Str(name)]);
            r.set_text("");
            (ctx.changed)();
            fill_devices(&list, &ctx);
        });
    }
    add_group.set_title(tr("Add a Device"));
    add_group.add(&add);

    fill_devices(&list, ctx);
    vec![list.group, add_group]
}

fn fill_devices(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    let count = ctx.cfg.borrow().count(&["input"], "device");
    if count == 0 {
        list.push(&empty_state(
            "input-mouse-symbolic",
            tr("No Single Devices"),
            tr("Add a device by its libinput name to give it settings of its own"),
        ));
        return;
    }
    for i in 0..count {
        let root = vec!["input".to_owned(), format!("device#{i}")];
        let name = match ctx.cfg.borrow().args(&refs(&root)).first() {
            Some(Arg::Str(name)) => name.clone(),
            _ => String::new(),
        };
        let expander = adw::ExpanderRow::new();
        expander.set_title(&gtk::glib::markup_escape_text(&name));

        let name_row = entry(tr("Device Name"));
        name_row.set_text(&name);
        {
            let (ctx, root, expander) = (ctx.clone(), root.clone(), expander.clone());
            name_row.connect_apply(move |r| {
                let text = r.text().trim().to_owned();
                if text.is_empty() {
                    return;
                }
                ctx.cfg
                    .borrow_mut()
                    .set_args(&refs(&root), &[Arg::Str(text.clone())]);
                expander.set_title(&gtk::glib::markup_escape_text(&text));
                (ctx.changed)();
            });
        }
        expander.add_row(&name_row);
        for field in pages::device_fields(pages::DeviceBlock::Device) {
            expander.add_row(&build_row(&field, &root, ctx, None).0);
        }
        let remove_row = adw::ActionRow::new();
        remove_row.set_title(tr("Remove This Device"));
        remove_row.set_subtitle(tr("It goes back to the touchpad or mouse settings"));
        let remove = trash_button(tr("Remove"));
        {
            let (ctx, root, list) = (ctx.clone(), root.clone(), list.clone());
            remove.connect_clicked(move |_| {
                ctx.cfg.borrow_mut().remove(&refs(&root));
                (ctx.changed)();
                let (ctx, list) = (ctx.clone(), list.clone());
                later(move || fill_devices(&list, &ctx));
            });
        }
        remove_row.add_suffix(&remove);
        expander.add_row(&remove_row);
        list.push(&expander);
    }
}

// layer rules

/// The `layer-rule` blocks: the panels screen sharing leaves out.
pub fn hidden_layers_group(ctx: &Ctx) -> adw::PreferencesGroup {
    let list = Dynamic::new(
        tr("Panels Hidden From Screen Sharing"),
        tr("Panels, launchers and notifications that calls, recordings and screenshot apps don't show. You still see them"),
    );
    let add = crate::rules::picker_button(
        "list-add-symbolic",
        tr("Add an Open Panel"),
        tr("No other panel is open. Type its name instead"),
        {
            let ctx = ctx.clone();
            Rc::new(move || {
                let used = hidden_layers(&ctx);
                ipc::layer_namespaces(&ipc::layers())
                    .iter()
                    .filter(|l| !l.namespace.is_empty() && !used.contains(&l.namespace))
                    .map(|l| crate::rules::suggestion(&l.namespace, &l.namespace, &l.layer))
                    .collect()
            })
        },
        {
            let (list, ctx) = (list.clone(), ctx.clone());
            Rc::new(move |name: &str| add_hidden_layer(&list, &ctx, name))
        },
    );
    list.group.set_header_suffix(Some(&add));
    fill_hidden_layers(&list, ctx);
    list.group
}

/// The name each `layer-rule` is for, in file order.
fn hidden_layers(ctx: &Ctx) -> Vec<String> {
    let cfg = ctx.cfg.borrow();
    (0..cfg.count(&[], "layer-rule"))
        .map(|i| {
            let node = format!("layer-rule#{i}");
            match cfg.get_prop(&[node.as_str(), "match"], "namespace") {
                Some(Arg::Str(name)) => name,
                _ => String::new(),
            }
        })
        .collect()
}

fn add_hidden_layer(list: &Dynamic, ctx: &Ctx, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    let known = hidden_layers(ctx).iter().position(|n| n == name);
    {
        let mut cfg = ctx.cfg.borrow_mut();
        let index = known.unwrap_or_else(|| cfg.add(&[], "layer-rule", &[]));
        let node = format!("layer-rule#{index}");
        cfg.set_prop(
            &[node.as_str(), "match"],
            "namespace",
            Arg::Str(name.to_owned()),
        );
        cfg.set_flag(&[node.as_str(), "hide-from-capture"], true);
    }
    (ctx.changed)();
    let (list, ctx) = (list.clone(), ctx.clone());
    later(move || fill_hidden_layers(&list, &ctx));
}

fn fill_hidden_layers(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    for (i, name) in hidden_layers(ctx).into_iter().enumerate() {
        let node = format!("layer-rule#{i}");
        let row = adw::SwitchRow::new();
        row.set_use_markup(false);
        row.set_title(if name.is_empty() {
            tr("No Name")
        } else {
            &name
        });
        let path = [node.as_str(), "hide-from-capture"];
        row.set_active(ctx.cfg.borrow().has(&path) && ctx.cfg.borrow().flag(&path, false));
        {
            let (ctx, node) = (ctx.clone(), node.clone());
            row.connect_active_notify(move |r| {
                ctx.cfg
                    .borrow_mut()
                    .set_flag(&[node.as_str(), "hide-from-capture"], r.is_active());
                (ctx.changed)();
            });
        }
        let remove = trash_button(tr("Remove"));
        {
            let (ctx, list) = (ctx.clone(), list.clone());
            remove.connect_clicked(move |_| {
                ctx.cfg.borrow_mut().remove(&[node.as_str()]);
                (ctx.changed)();
                let (ctx, list) = (ctx.clone(), list.clone());
                later(move || fill_hidden_layers(&list, &ctx));
            });
        }
        row.add_suffix(&remove);
        list.push(&row);
    }
    let add = entry(tr("Add by Name"));
    {
        let (ctx, list) = (ctx.clone(), list.clone());
        add.connect_apply(move |r| add_hidden_layer(&list, &ctx, &r.text()));
    }
    list.push(&add);
}

// container rules

pub fn container_rules_group(ctx: &Ctx) -> adw::PreferencesGroup {
    let list = Dynamic::new(
        tr("Container Rules"),
        tr("The first rule that fits a window decides its container. Only the first match line of a rule is shown, any others are left alone"),
    );
    let add_button = flat_button("list-add-symbolic", tr("Add Rule"));
    {
        let (ctx, list) = (ctx.clone(), list.clone());
        add_button.connect_clicked(move |_| {
            ctx.cfg.borrow_mut().add(&[], "container-rule", &[]);
            (ctx.changed)();
            let (list, ctx) = (list.clone(), ctx.clone());
            later(move || fill_container_rules(&list, &ctx));
        });
    }
    list.group.set_header_suffix(Some(&add_button));
    fill_container_rules(&list, ctx);
    list.group
}

pub fn layout_rules_group(ctx: &Ctx) -> adw::PreferencesGroup {
    let layouts = Dynamic::new(
        tr("Layout Rules"),
        tr("How windows that open on a display, or on one workspace of it, are laid out. The most specific rule that fits wins. A change applies to the next window that opens"),
    );
    let add_layout = flat_button("list-add-symbolic", tr("Add Rule"));
    {
        let (ctx, layouts) = (ctx.clone(), layouts.clone());
        add_layout.connect_clicked(move |_| {
            {
                // jff refuses a layout rule without a mode, so it starts with the default one
                let mut cfg = ctx.cfg.borrow_mut();
                let index = cfg.add(&[], "layout-rule", &[]);
                let node = format!("layout-rule#{index}");
                cfg.set_str(&[node.as_str(), "mode"], "auto");
            }
            (ctx.changed)();
            let (layouts, ctx) = (layouts.clone(), ctx.clone());
            later(move || fill_layout_rules(&layouts, &ctx));
        });
    }
    layouts.group.set_header_suffix(Some(&add_layout));
    fill_layout_rules(&layouts, ctx);
    layouts.group
}

/// "Workspace 1" to "Workspace 64" after "Any Workspace".
fn workspace_labels() -> Vec<String> {
    std::iter::once(tr("Any Workspace").to_owned())
        .chain((1..=pages::MAX_WORKSPACES).map(|n| trf!("Workspace {n}", n = n)))
        .collect()
}

fn fill_layout_rules(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    let count = ctx.cfg.borrow().count(&[], "layout-rule");
    if count == 0 {
        list.push(&empty_state(
            "view-grid-symbolic",
            tr("No Layout Rules"),
            tr("Without a rule a new window joins the container that has the keyboard"),
        ));
        return;
    }
    for i in 0..count {
        let node = format!("layout-rule#{i}");
        let summary = {
            let cfg = ctx.cfg.borrow();
            let place = match (
                cfg.get_prop(&[node.as_str(), "match"], "output"),
                cfg.get_prop(&[node.as_str(), "match"], "workspace"),
            ) {
                (Some(Arg::Str(output)), Some(Arg::Int(n))) => {
                    trf!("{output}, workspace {n}", output = output, n = n)
                }
                (Some(Arg::Str(output)), _) => output,
                _ => tr("Every display").to_owned(),
            };
            let mode = cfg.get_str(&[node.as_str(), "mode"]).unwrap_or_default();
            let mode = pages::LAYOUT_RULE_MODES
                .iter()
                .find(|(value, _)| *value == mode)
                .map_or(tr("Automatic"), |(_, label)| tr(label));
            format!("{place}: {mode}")
        };
        let expander = adw::ExpanderRow::new();
        expander.set_use_markup(false);
        expander.set_title(&summary);
        expander.set_subtitle(&trf!("Rule {n}", n = i + 1));
        let root = vec![node.clone()];
        let match_path = vec![node.clone(), "match".to_owned()];

        let workspace_row = adw::ComboRow::new();
        workspace_row.set_title(tr("Workspace"));
        workspace_row.set_subtitle(tr(
            "Needs a display, since every display has its own workspace 1",
        ));
        let labels = workspace_labels();
        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        workspace_row.set_model(Some(&gtk::StringList::new(&label_refs)));
        let has_output = matches!(
            ctx.cfg.borrow().get_prop(&refs(&match_path), "output"),
            Some(Arg::Str(ref s)) if !s.is_empty()
        );
        let current = match ctx.cfg.borrow().get_prop(&refs(&match_path), "workspace") {
            Some(Arg::Int(n)) if (1..=pages::MAX_WORKSPACES as i64).contains(&n) => n as u32,
            _ => 0,
        };
        workspace_row.set_selected(current);
        workspace_row.set_sensitive(has_output);
        {
            let (ctx, path) = (ctx.clone(), match_path.clone());
            workspace_row.connect_selected_notify(move |r| {
                {
                    let mut cfg = ctx.cfg.borrow_mut();
                    match r.selected() {
                        0 => crate::widgets::clear(&mut cfg, &path, Some("workspace")),
                        n => crate::widgets::write_arg(
                            &mut cfg,
                            &path,
                            Some("workspace"),
                            Arg::Int(i64::from(n)),
                        ),
                    }
                }
                (ctx.changed)();
            });
        }

        let output_row = crate::rules::output_combo(
            ctx,
            match_path.clone(),
            Some("output"),
            tr("Display"),
            tr("The display's name. Left alone, the rule is for every display"),
            tr("Every Display"),
            false,
        );
        {
            let workspace_row = workspace_row.clone();
            output_row.connect_selected_notify(move |r| {
                // Without a display a workspace would fit on every one of them, which jff
                // refuses, so it goes back to Any Workspace and the row is off.
                let on = r.selected() > 0;
                if !on {
                    workspace_row.set_selected(0);
                }
                workspace_row.set_sensitive(on);
            });
        }
        expander.add_row(&output_row);
        expander.add_row(&workspace_row);
        for field in pages::layout_rule_fields() {
            expander.add_row(&build_row(&field, &root, ctx, None).0);
        }

        let order_row = adw::ActionRow::new();
        order_row.set_title(tr("Order and Removal"));
        order_row.set_subtitle(tr(
            "Order does not matter: the most specific rule that fits wins",
        ));
        let remove = trash_button(tr("Remove This Rule"));
        {
            let (ctx, list) = (ctx.clone(), list.clone());
            remove.connect_clicked(move |_| {
                ctx.cfg
                    .borrow_mut()
                    .remove(&[format!("layout-rule#{i}").as_str()]);
                (ctx.changed)();
                let (ctx, list) = (ctx.clone(), list.clone());
                later(move || fill_layout_rules(&list, &ctx));
            });
        }
        order_row.add_suffix(&remove);
        expander.add_row(&order_row);
        list.push(&expander);
    }
}

fn fill_container_rules(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    let count = ctx.cfg.borrow().count(&[], "container-rule");
    if count == 0 {
        list.push(&empty_state(
            "view-dual-symbolic",
            tr("No Container Rules"),
            tr("A rule puts matching windows into a named container, or applies a saved layout to it"),
        ));
        return;
    }
    for i in 0..count {
        let node = format!("container-rule#{i}");
        let summary = {
            let cfg = ctx.cfg.borrow();
            let named = match cfg.get_str(&[node.as_str(), "name"]) {
                Some(name) if !name.is_empty() => name,
                _ => tr("Unnamed").to_owned(),
            };
            let matched = [
                ("app-id", tr("App ID")),
                ("title", tr("Title")),
                ("tag", tr("Tag")),
                ("not-app-id", tr("Not App ID")),
                ("not-title", tr("Title Without")),
                ("not-tag", tr("Not Tag")),
                ("process", tr("Program")),
                ("not-process", tr("Not Program")),
            ]
            .iter()
            .find_map(
                |(key, label)| match cfg.get_prop(&[node.as_str(), "match"], key) {
                    Some(Arg::Str(s)) => Some(format!("{}: {s}", tr(label))),
                    _ => None,
                },
            )
            .unwrap_or_else(|| tr("Any Window").to_owned());
            format!("{named}, {matched}")
        };
        let expander = adw::ExpanderRow::new();
        expander.set_title(&gtk::glib::markup_escape_text(&summary));
        expander.set_subtitle(&trf!("Rule {n}", n = i + 1));
        let root = vec![node];
        for row in crate::rules::match_rows(ctx, &root[0]) {
            expander.add_row(&row);
        }
        expander.add_row(&crate::rules::any_section(ctx, &root[0]));
        let mut name_row = None;
        let mut mode_row = None;
        for field in pages::container_rule_fields()
            .into_iter()
            .filter(|f| f.path.first() != Some(&"match"))
        {
            let row = build_row(&field, &root, ctx, None).0;
            expander.add_row(&row);
            match field.path {
                ["name"] => name_row = row.downcast::<adw::EntryRow>().ok(),
                ["mode"] => mode_row = row.downcast::<adw::ComboRow>().ok(),
                _ => {}
            }
        }
        // `mode` only works with a name, and jff refuses it without one, so it is off while the
        // name is empty and goes back to unset when the name is emptied.
        if let (Some(name_row), Some(mode_row)) = (name_row, mode_row) {
            mode_row.set_sensitive(!name_row.text().trim().is_empty());
            name_row.connect_changed(move |r| {
                let named = !r.text().trim().is_empty();
                if !named {
                    mode_row.set_selected(0);
                }
                mode_row.set_sensitive(named);
            });
        }
        let order_row = adw::ActionRow::new();
        order_row.set_title(tr("Order and Removal"));
        let up = flat_button("go-up-symbolic", tr("Move Up"));
        let down = flat_button("go-down-symbolic", tr("Move Down"));
        let remove = trash_button(tr("Remove This Rule"));
        up.set_sensitive(i > 0);
        down.set_sensitive(i + 1 < count);
        let refill = {
            let (ctx, list) = (ctx.clone(), list.clone());
            move || {
                (ctx.changed)();
                let (ctx, list) = (ctx.clone(), list.clone());
                later(move || fill_container_rules(&list, &ctx));
            }
        };
        {
            let (ctx, refill) = (ctx.clone(), refill.clone());
            up.connect_clicked(move |_| {
                ctx.cfg.borrow_mut().swap(&[], "container-rule", i, i - 1);
                refill();
            });
        }
        {
            let (ctx, refill) = (ctx.clone(), refill.clone());
            down.connect_clicked(move |_| {
                ctx.cfg.borrow_mut().swap(&[], "container-rule", i, i + 1);
                refill();
            });
        }
        {
            let ctx = ctx.clone();
            remove.connect_clicked(move |_| {
                ctx.cfg
                    .borrow_mut()
                    .remove(&[format!("container-rule#{i}").as_str()]);
                refill();
            });
        }
        order_row.add_suffix(&up);
        order_row.add_suffix(&down);
        order_row.add_suffix(&remove);
        expander.add_row(&order_row);
        list.push(&expander);
    }
}

// window rules

// keyboard shortcuts

pub fn binds_groups(ctx: &Ctx) -> Vec<adw::PreferencesGroup> {
    let list = Dynamic::new(
        tr("Shortcuts"),
        tr("Join modifiers and the key with +, like Alt+Return. Symbols go by name, like comma or minus"),
    );

    let add_group = adw::PreferencesGroup::new();
    add_group.set_title(tr("Add a Shortcut"));
    let add = entry(tr("Key Combination, for example Super+Return"));
    {
        let (ctx, list) = (ctx.clone(), list.clone());
        add.connect_apply(move |r| {
            let combo = r.text().trim().to_owned();
            if let Err(why) = actions::valid_combo(&combo) {
                (ctx.toast)(why);
                return;
            }
            {
                let mut cfg = ctx.cfg.borrow_mut();
                cfg.add(&["binds"], &combo, &[]);
                let last = format!("*#{}", cfg.child_names(&["binds"]).len() - 1);
                cfg.set_first_child(&["binds", last.as_str()], "terminal", &[]);
            }
            r.set_text("");
            (ctx.changed)();
            fill_binds(&list, &ctx);
        });
    }
    add_group.add(&add);

    fill_binds(&list, ctx);
    vec![list.group, add_group]
}

fn fill_binds(list: &Dynamic, ctx: &Ctx) {
    list.clear();
    let count = ctx.cfg.borrow().child_names(&["binds"]).len();
    if count == 0 {
        list.push(&empty_state(
            "input-keyboard-symbolic",
            tr("No Shortcuts"),
            tr("Add a key combination below to bind it to an action"),
        ));
        return;
    }
    for i in 0..count {
        list.push(&bind_row(list, ctx, i));
    }
}

fn bind_row(list: &Dynamic, ctx: &Ctx, index: usize) -> adw::ExpanderRow {
    let path = vec!["binds".to_owned(), format!("*#{index}")];
    let (combo, action, args) = {
        let cfg = ctx.cfg.borrow();
        let combo = cfg
            .child_names(&["binds"])
            .get(index)
            .cloned()
            .unwrap_or_default();
        let (action, args) = cfg.first_child(&refs(&path)).unwrap_or_default();
        (combo, action, args)
    };
    let args_text = actions::action_text(&action, &args);
    let expander = adw::ExpanderRow::new();
    expander.set_title(&gtk::glib::markup_escape_text(&combo));
    expander.set_subtitle(&gtk::glib::markup_escape_text(&format!(
        "{} {args_text}",
        tr(&action)
    )));

    let combo_row = entry(tr("Key Combination"));
    combo_row.set_text(&combo);
    {
        let (ctx, path, expander) = (ctx.clone(), path.clone(), expander.clone());
        combo_row.connect_apply(move |r| {
            let new = r.text().trim().to_owned();
            match actions::valid_combo(&new) {
                Ok(()) => {
                    ctx.cfg.borrow_mut().rename(&refs(&path), &new);
                    expander.set_title(&gtk::glib::markup_escape_text(&new));
                    (ctx.changed)();
                }
                Err(why) => (ctx.toast)(why),
            }
        });
    }

    // jff calls them by their English names, which a translation keeps next to its own
    let names: Vec<&str> = ACTIONS.iter().map(|(name, _)| tr(name)).collect();
    let action_row = adw::ComboRow::new();
    action_row.set_title(tr("Action"));
    action_row.set_model(Some(&gtk::StringList::new(&names)));
    // search in the popup needs to know which property of a StringObject to match on
    action_row.set_expression(Some(&gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        gtk::Expression::NONE,
        "string",
    )));
    action_row.set_enable_search(true);
    action_row.set_selected(
        ACTIONS
            .iter()
            .position(|(name, _)| *name == action)
            .map_or(gtk::INVALID_LIST_POSITION, |p| p as u32),
    );

    let args_row = entry(tr("Arguments"));
    args_row.set_text(&args_text);
    args_row.set_visible(actions::kind_of(&action) != ArgKind::None);
    args_row.set_title(if actions::kind_of(&action) == ArgKind::Step {
        tr("Step in Percent, Optional")
    } else {
        tr("Arguments")
    });

    // action and arguments get written together, and only if they make sense together
    let write = {
        let (ctx, path, expander, args_row) = (
            ctx.clone(),
            path.clone(),
            expander.clone(),
            args_row.clone(),
        );
        Rc::new(
            move |name: &str| match actions::action_args(name, &args_row.text()) {
                Ok(parsed) => {
                    args_row.remove_css_class("error");
                    ctx.cfg
                        .borrow_mut()
                        .set_first_child(&refs(&path), name, &parsed);
                    expander.set_subtitle(&gtk::glib::markup_escape_text(&format!(
                        "{} {}",
                        tr(name),
                        actions::action_text(name, &parsed)
                    )));
                    (ctx.changed)();
                }
                Err(why) => {
                    args_row.add_css_class("error");
                    (ctx.toast)(why);
                }
            },
        )
    };
    {
        let (write, args_row) = (write.clone(), args_row.clone());
        action_row.connect_selected_notify(move |r| {
            let Some((name, kind)) = ACTIONS.get(r.selected() as usize) else {
                return;
            };
            args_row.set_visible(*kind != ArgKind::None);
            args_row.set_title(if *kind == ArgKind::Step {
                tr("Step in Percent, Optional")
            } else {
                tr("Arguments")
            });
            if kind.optional() || !args_row.text().is_empty() {
                write(*name);
            } else {
                args_row.add_css_class("error");
            }
        });
    }
    {
        let action_row = action_row.clone();
        args_row.connect_apply(move |_| {
            if let Some((name, _)) = ACTIONS.get(action_row.selected() as usize) {
                write(*name);
            }
        });
    }

    let remove_row = adw::ActionRow::new();
    remove_row.set_title(tr("Remove This Shortcut"));
    let remove = trash_button(tr("Remove"));
    {
        let (ctx, path, list) = (ctx.clone(), path.clone(), list.clone());
        remove.connect_clicked(move |_| {
            ctx.cfg.borrow_mut().remove(&refs(&path));
            (ctx.changed)();
            let (ctx, list) = (ctx.clone(), list.clone());
            later(move || fill_binds(&list, &ctx));
        });
    }
    remove_row.add_suffix(&remove);

    expander.add_row(&combo_row);
    expander.add_row(&action_row);
    expander.add_row(&args_row);
    expander.add_row(&remove_row);
    expander
}
