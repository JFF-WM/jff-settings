//! The Window Rules page.
//!
//! A rule is a folded row with a summary of what it does, and in it sections: which windows it
//! fits, where they open, their size and position, how they look and behave. The app id, title,
//! tag, display and container are picked from what jff reports through its control socket (the
//! open windows and the connected displays), and can still be typed. A line can also be turned
//! around (`not-app-id`, `not-title`, `not-tag`), and an `any { }` list gives alternatives: the
//! rule fits a window when its own lines do and one alternative does.
//! Every row writes as it is changed, there is nothing to confirm.

use crate::lists::{empty_state, flat_button, later, trash_button, Dynamic};
use crate::pages::{self, Field};
use crate::widgets::{build_row, clear, read_arg, refs, text_entry, write_arg};
use crate::Ctx;
use adw::prelude::*;
use gtk4 as gtk;
use jff_settings_core::{ipc, modes, Arg, JffConfig};
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// One thing a picker offers: what gets written, and how it is shown.
#[derive(Clone)]
pub(crate) struct Suggestion {
    pub value: String,
    pub title: String,
    pub subtitle: String,
}

pub(crate) fn suggestion(value: &str, title: &str, subtitle: &str) -> Suggestion {
    Suggestion {
        value: value.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
    }
}

/// A searchable list in a popover. `source` is asked every time it opens, so what jff reports
/// is fresh, and `on_pick` gets the value of the row that was chosen.
pub(crate) fn picker_popover(
    empty: &str,
    source: Rc<dyn Fn() -> Vec<Suggestion>>,
    on_pick: Rc<dyn Fn(&str)>,
) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Search"));
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("navigation-sidebar");
    let placeholder = gtk::Label::new(Some(empty));
    placeholder.add_css_class("dim-label");
    placeholder.set_wrap(true);
    placeholder.set_max_width_chars(34);
    placeholder.set_margin_top(12);
    placeholder.set_margin_bottom(12);
    placeholder.set_margin_start(12);
    placeholder.set_margin_end(12);
    list.set_placeholder(Some(&placeholder));
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(&list));
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroller.set_min_content_width(360);
    scroller.set_min_content_height(90);
    scroller.set_max_content_height(340);
    scroller.set_propagate_natural_height(true);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.set_margin_top(6);
    content.set_margin_bottom(6);
    content.set_margin_start(6);
    content.set_margin_end(6);
    content.append(&search);
    content.append(&scroller);
    popover.set_child(Some(&content));

    let items: Rc<RefCell<Vec<Suggestion>>> = Rc::default();
    {
        let (items, search) = (items.clone(), search.clone());
        list.set_filter_func(move |row| {
            let query = search.text().to_lowercase();
            if query.is_empty() {
                return true;
            }
            items.borrow().get(row.index() as usize).is_some_and(|s| {
                format!("{} {}", s.title, s.subtitle)
                    .to_lowercase()
                    .contains(&query)
            })
        });
    }
    {
        let list = list.clone();
        search.connect_search_changed(move |_| list.invalidate_filter());
    }
    {
        let (list, items, search) = (list.clone(), items.clone(), search.clone());
        popover.connect_show(move |_| {
            search.set_text("");
            // rows only: the placeholder is a child of the list too and must stay
            while let Some(row) = list.row_at_index(0) {
                list.remove(&row);
            }
            let found = source();
            for s in &found {
                let row = adw::ActionRow::new();
                row.set_use_markup(false);
                row.set_title(&s.title);
                row.set_subtitle(&s.subtitle);
                row.set_subtitle_lines(1);
                row.set_activatable(true);
                list.append(&row);
            }
            *items.borrow_mut() = found;
            search.grab_focus();
        });
    }
    {
        let (items, popover) = (items.clone(), popover.clone());
        list.connect_row_activated(move |_, row| {
            let value = items
                .borrow()
                .get(row.index() as usize)
                .map(|s| s.value.clone());
            if let Some(value) = value {
                popover.popdown();
                on_pick(&value);
            }
        });
    }
    popover
}

/// [`picker_popover`] behind a flat icon button.
pub(crate) fn picker_button(
    icon: &str,
    tooltip: &str,
    empty: &str,
    source: Rc<dyn Fn() -> Vec<Suggestion>>,
    on_pick: Rc<dyn Fn(&str)>,
) -> gtk::MenuButton {
    let button = gtk::MenuButton::new();
    button.set_icon_name(icon);
    button.set_tooltip_text(Some(tooltip));
    button.set_valign(gtk::Align::Center);
    button.add_css_class("flat");
    button.set_popover(Some(&picker_popover(empty, source, on_pick)));
    button
}

// what jff and the system can offer

/// The apps that have a window open right now, as jff reports them.
fn app_suggestions() -> Vec<Suggestion> {
    let windows = ipc::windows();
    let mut out: Vec<Suggestion> = Vec::new();
    for (id, count) in ipc::app_ids(&windows) {
        let titles: Vec<&str> = windows
            .iter()
            .filter(|w| w.app_id == id)
            .map(|w| w.title.as_str())
            .filter(|t| !t.is_empty())
            .take(2)
            .collect();
        let subtitle = if titles.is_empty() {
            format!("{count} window{}", if count == 1 { "" } else { "s" })
        } else {
            titles.join(", ")
        };
        out.push(suggestion(&id, &id, &subtitle));
    }
    out
}

/// Titles of the open windows, only the ones of `app_id` when there is one.
fn title_suggestions(app_id: Option<String>) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = Vec::new();
    for window in ipc::windows() {
        if window.title.is_empty() {
            continue;
        }
        if app_id.as_ref().is_some_and(|id| *id != window.app_id) {
            continue;
        }
        if out.iter().any(|s| s.value == window.title) {
            continue;
        }
        out.push(suggestion(&window.title, &window.title, &window.app_id));
    }
    out
}

/// Tags of the open windows, and the ones the rules give.
fn tag_suggestions(cfg: &JffConfig) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = Vec::new();
    for window in ipc::windows() {
        if let Some(tag) = window.tag.filter(|t| !t.is_empty()) {
            if !out.iter().any(|s| s.value == tag) {
                out.push(suggestion(
                    &tag,
                    &tag,
                    &format!("On a window of {}", window.app_id),
                ));
            }
        }
    }
    for i in 0..cfg.count(&[], "window-rule") {
        let node = format!("window-rule#{i}");
        if let Some(tag) = cfg
            .get_str(&[node.as_str(), "tag"])
            .filter(|t| !t.is_empty())
        {
            if !out.iter().any(|s| s.value == tag) {
                out.push(suggestion(&tag, &tag, "Given by a window rule"));
            }
        }
    }
    out
}

/// Names of containers the config knows: templates, container rules, and the rules that open
/// windows in one.
fn container_suggestions(cfg: &JffConfig) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = Vec::new();
    let mut add = |name: Option<String>, why: &str| {
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            if !out.iter().any(|s| s.value == name) {
                out.push(suggestion(&name, &name, why));
            }
        }
    };
    for i in 0..cfg.count(&[], "container-template") {
        let node = format!("container-template#{i}");
        let name = match cfg.args(&[node.as_str()]).first() {
            Some(Arg::Str(name)) => Some(name.clone()),
            _ => None,
        };
        add(name, "A container template");
    }
    for i in 0..cfg.count(&[], "container-rule") {
        let node = format!("container-rule#{i}");
        add(cfg.get_str(&[node.as_str(), "name"]), "A container rule");
    }
    for i in 0..cfg.count(&[], "window-rule") {
        let node = format!("window-rule#{i}");
        add(
            cfg.get_str(&[node.as_str(), "open-in-container"]),
            "Used by a window rule",
        );
    }
    out
}

// rows

/// An entry for the `match` property `key` of the rule `node` (`window-rule#2`), with a button
/// that lists what can be picked.
fn match_entry(ctx: &Ctx, node: &str, key: &'static str, title: &str) -> adw::EntryRow {
    match_entry_at(ctx, vec![node.to_owned(), "match".to_owned()], key, title)
}

/// [`match_entry`] for any `match` node: `path` is the first one of a rule, or one alternative of
/// its `any { }`. `key` may be a negated one (`not-title`), which offers what the plain one does.
fn match_entry_at(ctx: &Ctx, path: Vec<String>, key: &'static str, title: &str) -> adw::EntryRow {
    let base = key.strip_prefix("not-").unwrap_or(key);
    let row = text_entry(title, path.clone(), Some(key), ctx);
    let source: Rc<dyn Fn() -> Vec<Suggestion>> = match base {
        "app-id" => Rc::new(app_suggestions),
        "title" => {
            let ctx = ctx.clone();
            Rc::new(move || {
                let app = match ctx.cfg.borrow().get_prop(&refs(&path), "app-id") {
                    Some(Arg::Str(app)) if !app.is_empty() => Some(app),
                    _ => None,
                };
                title_suggestions(app)
            })
        }
        _ => {
            let ctx = ctx.clone();
            Rc::new(move || tag_suggestions(&ctx.cfg.borrow()))
        }
    };
    let (tooltip, empty) = match base {
        "app-id" => (
            "Pick an App",
            "No open windows to pick from. Open the app first, or type its app id",
        ),
        "title" => (
            "Pick a Window Title",
            "No open window to take a title from. Open the app first, or type it",
        ),
        _ => (
            "Pick a Tag",
            "No tags yet. Type one, or give a window a tag with a rule",
        ),
    };
    let target = row.clone();
    let button = picker_button(
        "view-list-symbolic",
        tooltip,
        empty,
        source,
        Rc::new(move |value: &str| target.set_text(value)),
    );
    row.add_suffix(&button);
    row
}

/// The app, title and tag rows of a rule, and the same turned around. Container rules use them
/// too.
pub(crate) fn match_rows(ctx: &Ctx, node: &str) -> Vec<gtk::Widget> {
    vec![
        match_entry(ctx, node, "app-id", "App").upcast(),
        match_entry(ctx, node, "title", "Title Contains").upcast(),
        match_entry(ctx, node, "tag", "Tag").upcast(),
        match_entry(ctx, node, "not-app-id", "Not This App").upcast(),
        match_entry(ctx, node, "not-title", "Title Doesn't Contain").upcast(),
        match_entry(ctx, node, "not-tag", "Doesn't Have Tag").upcast(),
    ]
}

/// The `match` lines a rule's rows edit, as the static key they are written with.
fn match_key(key: &str) -> Option<&'static str> {
    Some(match key {
        "app-id" => "app-id",
        "title" => "title",
        "tag" => "tag",
        "not-app-id" => "not-app-id",
        "not-title" => "not-title",
        "not-tag" => "not-tag",
        _ => return None,
    })
}

// the `any { }` of a rule

/// The lines an alternative of `any { }` is edited with, and what each is called.
const ALTERNATIVE_ROWS: [(&str, &str); 6] = [
    ("app-id", "App"),
    ("title", "Title Contains"),
    ("tag", "Tag"),
    ("not-app-id", "Not This App"),
    ("not-title", "Title Doesn't Contain"),
    ("not-tag", "Doesn't Have Tag"),
];

/// What the `any { }` of one rule shows: a folded row for each alternative, with the lines
/// inside it, and a button that adds one.
///
/// An alternative is a `match` line inside `any`, and jff refuses an empty one (and an empty
/// `any`), so one only exists in the config once it has a line. A new, empty alternative is on
/// show but has no node yet (`pending`), and one whose last line is cleared goes away.
struct Alternatives {
    /// The rule: `window-rule#2`, or `container-rule#0`.
    node: String,
    expander: adw::ExpanderRow,
    /// What the rows write with: its `changed` also looks at the alternatives afterwards.
    ctx: RefCell<Option<Ctx>>,
    /// What the last fill put in the expander, so the next one can take it out.
    rows: RefCell<Vec<gtk::Widget>>,
    /// The folded rows and the alternative each stands for, to say what it fits.
    titled: RefCell<Vec<(adw::ExpanderRow, usize)>>,
    add: RefCell<Option<gtk::MenuButton>>,
    /// How many alternatives the config had at the last fill.
    shown: Cell<usize>,
    pending: Cell<bool>,
}

fn alternative_path(node: &str, index: usize) -> Vec<String> {
    vec![node.to_owned(), "any".to_owned(), format!("match#{index}")]
}

fn alternative_count(cfg: &JffConfig, node: &str) -> usize {
    cfg.count(&[node, "any"], "match")
}

/// What one `match` line asks, in words, for the folded rows.
fn match_phrases(cfg: &JffConfig, path: &[&str]) -> Vec<String> {
    let text = |key: &str| match cfg.get_prop(path, key) {
        Some(Arg::Str(s)) if !s.is_empty() => Some(s),
        _ => None,
    };
    let mut out: Vec<String> = Vec::new();
    if let Some(app) = text("app-id") {
        out.push(app);
    }
    if let Some(app) = text("not-app-id") {
        out.push(format!("not {app}"));
    }
    if let Some(title) = text("title") {
        out.push(format!("title has “{title}”"));
    }
    if let Some(title) = text("not-title") {
        out.push(format!("title lacks “{title}”"));
    }
    if let Some(tag) = text("tag") {
        out.push(format!("tagged {tag}"));
    }
    if let Some(tag) = text("not-tag") {
        out.push(format!("not tagged {tag}"));
    }
    match cfg.get_prop(path, "dialog") {
        Some(Arg::Bool(true)) => out.push("dialogs".to_owned()),
        Some(Arg::Bool(false)) => out.push("not dialogs".to_owned()),
        _ => {}
    }
    match cfg.get_prop(path, "restored") {
        Some(Arg::Bool(true)) => out.push("restored windows".to_owned()),
        Some(Arg::Bool(false)) => out.push("not restored windows".to_owned()),
        _ => {}
    }
    out
}

fn alternative_title(cfg: &JffConfig, node: &str, index: usize) -> String {
    let at = format!("match#{index}");
    let phrases = match_phrases(cfg, &[node, "any", at.as_str()]);
    if phrases.is_empty() {
        "Empty Alternative".to_owned()
    } else {
        phrases.join(" + ")
    }
}

/// The “Or Any of These” row of the rule or container rule `node`.
pub(crate) fn any_section(base: &Ctx, node: &str) -> gtk::Widget {
    let expander = adw::ExpanderRow::new();
    expander.set_use_markup(false);
    expander.set_title("Or Any of These");
    let state = Rc::new(Alternatives {
        node: node.to_owned(),
        expander: expander.clone(),
        ctx: RefCell::new(None),
        rows: RefCell::default(),
        titled: RefCell::default(),
        add: RefCell::new(None),
        shown: Cell::new(0),
        pending: Cell::new(false),
    });
    let ctx = Ctx {
        cfg: base.cfg.clone(),
        toast: base.toast.clone(),
        changed: {
            let (changed, state) = (base.changed.clone(), Rc::downgrade(&state));
            Rc::new(move || {
                changed();
                if let Some(state) = state.upgrade() {
                    after_alternative_edit(&state);
                }
            })
        },
    };
    *state.ctx.borrow_mut() = Some(ctx);
    fill_alternatives(&state);
    expander.upcast()
}

fn fill_alternatives(state: &Rc<Alternatives>) {
    let Some(ctx) = state.ctx.borrow().clone() else {
        return;
    };
    for row in state.rows.borrow_mut().drain(..) {
        state.expander.remove(&row);
    }
    state.titled.borrow_mut().clear();
    let count = alternative_count(&ctx.cfg.borrow(), &state.node);
    state.shown.set(count);
    for index in 0..count + usize::from(state.pending.get()) {
        let row = alternative_row(state, &ctx, index);
        state.expander.add_row(&row);
        state.rows.borrow_mut().push(row.upcast());
    }

    let add_row = adw::ActionRow::new();
    add_row.set_use_markup(false);
    add_row.set_title("Add an Alternative");
    add_row.set_subtitle("Pick one of the open apps, or start empty");
    let add = picker_button(
        "list-add-symbolic",
        "Add an Alternative",
        "",
        Rc::new(|| {
            let mut all = vec![suggestion("", "Empty Alternative", "Start from nothing")];
            all.extend(app_suggestions());
            all
        }),
        {
            let (state, ctx) = (state.clone(), ctx.clone());
            Rc::new(move |value: &str| add_alternative(&state, &ctx, value))
        },
    );
    // one empty alternative at a time: it takes the place the next one would
    add.set_sensitive(!state.pending.get());
    add_row.add_suffix(&add);
    *state.add.borrow_mut() = Some(add);
    state.expander.add_row(&add_row);
    state.rows.borrow_mut().push(add_row.upcast());
    describe_alternatives(state);
}

fn alternative_row(state: &Rc<Alternatives>, ctx: &Ctx, index: usize) -> adw::ExpanderRow {
    let row = adw::ExpanderRow::new();
    row.set_use_markup(false);
    row.set_title(&alternative_title(&ctx.cfg.borrow(), &state.node, index));
    row.set_subtitle(if index == 0 { "One of" } else { "Or" });
    // the empty one that was just added starts unfolded
    row.set_expanded(index >= state.shown.get());
    let path = alternative_path(&state.node, index);
    for (key, title) in ALTERNATIVE_ROWS {
        row.add_row(&match_entry_at(ctx, path.clone(), key, title));
    }
    let remove_row = adw::ActionRow::new();
    remove_row.set_use_markup(false);
    remove_row.set_title("Remove This Alternative");
    let remove = trash_button("Remove This Alternative");
    {
        let (state, ctx) = (state.clone(), ctx.clone());
        remove.connect_clicked(move |_| {
            if index < state.shown.get() {
                ctx.cfg
                    .borrow_mut()
                    .remove(&refs(&alternative_path(&state.node, index)));
                (ctx.changed)();
            } else {
                state.pending.set(false);
                let state = state.clone();
                later(move || fill_alternatives(&state));
            }
        });
    }
    remove_row.add_suffix(&remove);
    row.add_row(&remove_row);
    state.titled.borrow_mut().push((row.clone(), index));
    row
}

/// The add button: an app writes a first line at once, “Empty Alternative” shows an empty one.
fn add_alternative(state: &Rc<Alternatives>, ctx: &Ctx, app_id: &str) {
    if app_id.is_empty() {
        state.pending.set(true);
        let state = state.clone();
        later(move || fill_alternatives(&state));
        return;
    }
    let index = alternative_count(&ctx.cfg.borrow(), &state.node);
    ctx.cfg.borrow_mut().set_prop(
        &refs(&alternative_path(&state.node, index)),
        "app-id",
        Arg::Str(app_id.to_owned()),
    );
    (ctx.changed)();
}

/// After every edit of an alternative: drop an `any` with nothing in it (jff refuses it), and
/// rebuild the rows when an alternative came or went, so that each row points at its own node.
fn after_alternative_edit(state: &Rc<Alternatives>) {
    let Some(ctx) = state.ctx.borrow().clone() else {
        return;
    };
    let count = {
        let mut cfg = ctx.cfg.borrow_mut();
        cfg.remove_if_empty(&[state.node.as_str(), "any"]);
        alternative_count(&cfg, &state.node)
    };
    let shown = state.shown.get();
    if count > shown {
        if state.pending.replace(false) {
            // the empty alternative got its first line, its row is the new one
            state.shown.set(count);
            if let Some(add) = state.add.borrow().as_ref() {
                add.set_sensitive(true);
            }
        } else {
            // one was added from the list, it has no row yet
            let state = state.clone();
            later(move || fill_alternatives(&state));
        }
    } else if count < shown {
        // one lost its last line, the rows after it have moved up
        let state = state.clone();
        later(move || fill_alternatives(&state));
    }
    describe_alternatives(state);
}

/// The titles of the folded alternatives and what the whole list says.
fn describe_alternatives(state: &Rc<Alternatives>) {
    let Some(ctx) = state.ctx.borrow().clone() else {
        return;
    };
    let cfg = ctx.cfg.borrow();
    for (row, index) in state.titled.borrow().iter() {
        row.set_title(&alternative_title(&cfg, &state.node, *index));
    }
    state
        .expander
        .set_subtitle(&match alternative_count(&cfg, &state.node) {
            0 => "None. The rule fits whatever its other lines fit".to_owned(),
            1 => "The window has to fit this one too".to_owned(),
            n => format!("The window has to fit one of these {n}"),
        });
}

/// `open-on-output`: Default, the display with the pointer, and every display jff knows.
fn display_row(ctx: &Ctx, root: &[String]) -> gtk::Widget {
    let path: Vec<String> = root
        .iter()
        .cloned()
        .chain(["open-on-output".to_owned()])
        .collect();
    output_combo(
        ctx,
        path,
        None,
        "Display",
        "Where the window shows up",
        "Default",
        true,
    )
    .upcast()
}

/// A list of the displays jff knows, with `unset` first, that writes the display's name to
/// `path` (as the property `prop` when given) and removes it again for `unset`. `pointer` adds
/// the display with the pointer, which only `open-on-output` understands.
pub(crate) fn output_combo(
    ctx: &Ctx,
    path: Vec<String>,
    prop: Option<&'static str>,
    title: &str,
    subtitle: &str,
    unset: &str,
    pointer: bool,
) -> adw::ComboRow {
    let mut items: Vec<(Option<String>, String)> = vec![(None, unset.to_owned())];
    if pointer {
        items.push((
            Some("pointer".to_owned()),
            "Display With the Pointer".to_owned(),
        ));
    }
    let mut add = |name: &str, label: String| {
        if !items.iter().any(|(v, _)| v.as_deref() == Some(name)) {
            items.push((Some(name.to_owned()), label));
        }
    };
    for output in ipc::outputs() {
        let label = if output.width > 0 {
            format!("{} ({} × {})", output.name, output.width, output.height)
        } else {
            output.name.clone()
        };
        add(&output.name, label);
    }
    for display in modes::list() {
        let label = if display.description.is_empty() {
            display.name.clone()
        } else {
            format!("{} ({})", display.name, display.description)
        };
        add(&display.name, label);
    }
    {
        let cfg = ctx.cfg.borrow();
        for i in 0..cfg.count(&["outputs"], "output") {
            let key = format!("output#{i}");
            if let Some(Arg::Str(name)) = cfg.args(&["outputs", key.as_str()]).first() {
                add(name, name.clone());
            }
        }
    }
    let current = read_arg(&ctx.cfg.borrow(), &path, prop)
        .and_then(|a| a.as_str().map(str::to_owned))
        .filter(|v| !v.is_empty());
    let selected = match &current {
        None => 0,
        Some(value) => match items.iter().position(|(v, _)| v.as_deref() == Some(value)) {
            Some(i) => i,
            None => {
                items.push((Some(value.clone()), format!("{value} (not connected)")));
                items.len() - 1
            }
        },
    };
    let row = adw::ComboRow::new();
    row.set_use_markup(false);
    row.set_title(title);
    row.set_subtitle(subtitle);
    let labels: Vec<&str> = items.iter().map(|(_, label)| label.as_str()).collect();
    row.set_model(Some(&gtk::StringList::new(&labels)));
    row.set_selected(selected as u32);
    let ctx = ctx.clone();
    row.connect_selected_notify(move |r| {
        let Some((value, _)) = items.get(r.selected() as usize) else {
            return;
        };
        {
            let mut cfg = ctx.cfg.borrow_mut();
            match value {
                None => clear(&mut cfg, &path, prop),
                Some(v) => write_arg(&mut cfg, &path, prop, Arg::Str(v.clone())),
            }
        }
        (ctx.changed)();
    });
    row
}

/// `open-in-container`: an entry that offers the container names the config has.
fn container_row(ctx: &Ctx, root: &[String], title: &str) -> gtk::Widget {
    let path: Vec<String> = root
        .iter()
        .cloned()
        .chain(["open-in-container".to_owned()])
        .collect();
    let row = text_entry(title, path, None, ctx);
    let source: Rc<dyn Fn() -> Vec<Suggestion>> = {
        let ctx = ctx.clone();
        Rc::new(move || container_suggestions(&ctx.cfg.borrow()))
    };
    let target = row.clone();
    row.add_suffix(&picker_button(
        "view-list-symbolic",
        "Pick a Container",
        "No containers yet. Type a name, the window starts a container with it. Needs Tiling Containers",
        source,
        Rc::new(move |value: &str| target.set_text(value)),
    ));
    row.upcast()
}

fn field_row(field: &Field, root: &[String], ctx: &Ctx) -> gtk::Widget {
    match (field.path, field.prop) {
        (["match"], Some(key)) if match_key(key).is_some() => {
            let key = match_key(key).unwrap_or("tag");
            match_entry(ctx, &root[0], key, field.title).upcast()
        }
        (["open-on-output"], None) => display_row(ctx, root),
        (["open-in-container"], None) => container_row(ctx, root, field.title),
        _ => build_row(field, root, ctx, None).0,
    }
}

// summaries

fn pretty_flag(cfg: &JffConfig, node: &str, key: &str) -> bool {
    cfg.has(&[node, key]) && cfg.flag(&[node, key], false)
}

/// What the rule fits, and what it does, for the folded row.
fn summary(cfg: &JffConfig, node: &str) -> (String, String) {
    let mut who = match_phrases(cfg, &[node, "match"]);
    // `any { }`: one of the alternatives has to fit too
    let alternatives: Vec<String> = (0..alternative_count(cfg, node))
        .map(|index| {
            let at = format!("match#{index}");
            match_phrases(cfg, &[node, "any", at.as_str()]).join(" + ")
        })
        .filter(|text| !text.is_empty())
        .collect();
    match alternatives.as_slice() {
        [] => {}
        [one] => who.push(one.clone()),
        many => who.push(format!("({})", many.join(" or "))),
    }
    let title = if who.is_empty() {
        "Every Window".to_owned()
    } else {
        who.join(", ")
    };

    let mut does: Vec<String> = Vec::new();
    match cfg.get_str(&[node, "open-on-output"]).as_deref() {
        Some("pointer") => does.push("on the pointer's display".to_owned()),
        Some(name) if !name.is_empty() => does.push(format!("on {name}")),
        _ => {}
    }
    if let Some(n) = cfg.get_int(&[node, "open-workspace"]) {
        does.push(format!("workspace {n}"));
    }
    if let Some(name) = cfg
        .get_str(&[node, "open-in-container"])
        .filter(|n| !n.is_empty())
    {
        does.push(format!("container {name}"));
    }
    if cfg.has(&[node, "open-maximized"]) {
        does.push(if cfg.flag(&[node, "open-maximized"], true) {
            "maximized".to_owned()
        } else {
            "not maximized".to_owned()
        });
    }
    if let [Arg::Int(w), Arg::Int(h)] = cfg.args(&[node, "open-size"]).as_slice() {
        does.push(format!("{w} × {h}"));
    }
    if let [Arg::Int(x), Arg::Int(y)] = cfg.args(&[node, "open-position"]).as_slice() {
        does.push(format!("at {x}, {y}"));
    }
    for (key, text) in [
        ("open-centered", "centered"),
        ("floating", "floating"),
        ("always-on-top", "always on top"),
        ("sticky", "on every workspace"),
        ("live-suggest", "live spell suggestions"),
    ] {
        if pretty_flag(cfg, node, key) {
            does.push(text.to_owned());
        }
    }
    if let Some(opacity) = cfg.get_float(&[node, "opacity"]) {
        does.push(format!("{}% opaque", (opacity * 100.0).round() as i64));
    }
    if let Some(height) = cfg.get_int(&[node, "csd-height"]) {
        does.push(format!("{height} px titlebar"));
    }
    if let [Arg::Int(w), Arg::Int(h)] = cfg.args(&[node, "scale-resolution"]).as_slice() {
        does.push(format!("drawn at {w} × {h}"));
    }
    if let Some(factor) = cfg.get_float(&[node, "scale-factor"]) {
        does.push(format!(
            "drawn at {}% size",
            (factor * 100.0).round() as i64
        ));
    }
    if let Some(filter) = cfg.get_str(&[node, "scale-filter"]) {
        does.push(format!("{filter} scaling"));
    }
    if let Some(fps) = cfg.get_int(&[node, "fps-limit"]) {
        does.push(format!("at most {fps} fps"));
    }
    if let Some(rate) = cfg
        .get_str(&[node, "content-frame-rate"])
        .filter(|r| !r.is_empty())
    {
        does.push(format!("content at {rate} fps"));
    }
    if let Some(kind) = cfg.get_str(&[node, "content-type"]) {
        does.push(format!("content: {kind}"));
    }
    if let Some(tag) = cfg.get_str(&[node, "tag"]).filter(|t| !t.is_empty()) {
        does.push(format!("tag {tag}"));
    }
    if let Some(n) = cfg.get_int(&[node, "sdr-white"]) {
        does.push(format!("SDR white {n}"));
    }
    if cfg.has(&[node, "sdr"]) && cfg.flag(&[node, "sdr"], true) {
        does.push("read as sRGB".to_owned());
    }
    let subtitle = if does.is_empty() {
        "Does nothing yet".to_owned()
    } else {
        let mut text = does.join(" · ");
        if let Some(first) = text.get(..1) {
            text = format!("{}{}", first.to_uppercase(), &text[1..]);
        }
        text
    };
    (title, subtitle)
}

/// What jff refuses in this combination, the same checks it makes when it loads the file.
fn conflict(cfg: &JffConfig, node: &str) -> Option<String> {
    let floating = pretty_flag(cfg, node, "floating");
    let maximized = cfg.has(&[node, "open-maximized"]) && cfg.flag(&[node, "open-maximized"], true);
    let container = cfg
        .get_str(&[node, "open-in-container"])
        .is_some_and(|n| !n.trim().is_empty());
    let position = cfg.has(&[node, "open-position"]);
    let centered = pretty_flag(cfg, node, "open-centered");
    let resolution = cfg.has(&[node, "scale-resolution"]);
    let factor = cfg.has(&[node, "scale-factor"]);
    if resolution && factor {
        return Some(
            "Render Resolution and Render Scale both say the render size, use one".to_owned(),
        );
    }
    if !resolution
        && !factor
        && ["scale-aspect", "scale-filter", "scale-sharpness"]
            .iter()
            .any(|key| cfg.has(&[node, *key]))
    {
        return Some(
            "Aspect Ratio, Scaling Filter and Sharpness need a Render Resolution or Render Scale"
                .to_owned(),
        );
    }
    if !cfg.has(&[node, "csd-height"])
        && (cfg.has(&[node, "csd-opacity"]) || pretty_flag(cfg, node, "csd-blur"))
    {
        return Some("Titlebar Opacity and Blur need a Titlebar Height".to_owned());
    }
    if floating && maximized {
        return Some("Floating and Open Maximized ask for opposite things".to_owned());
    }
    if floating && container {
        return Some("Floating and Open in Container ask for opposite things".to_owned());
    }
    if position && centered {
        return Some("Open Position and Open Centered both say where the window goes".to_owned());
    }
    if (position || centered) && maximized {
        return Some(
            "A position or centering makes the window float, Open Maximized asks for the opposite"
                .to_owned(),
        );
    }
    if (position || centered) && container {
        return Some(
            "A container places the window, so it can't have a position or be centered".to_owned(),
        );
    }
    None
}

struct RuleRow {
    expander: adw::ExpanderRow,
    conflict: adw::ActionRow,
    node: String,
}

fn refresh_rows(rows: &RefCell<Vec<RuleRow>>, cfg: &RefCell<JffConfig>) {
    let cfg = cfg.borrow();
    for row in rows.borrow().iter() {
        let (title, subtitle) = summary(&cfg, &row.node);
        row.expander.set_title(&title);
        row.expander.set_subtitle(&subtitle);
        match conflict(&cfg, &row.node) {
            Some(text) => {
                row.conflict.set_subtitle(&text);
                row.conflict.set_visible(true);
            }
            None => row.conflict.set_visible(false),
        }
    }
}

// the page

pub fn rules_group(base: &Ctx) -> adw::PreferencesGroup {
    // every edit also brings the folded rows up to date
    let live: Rc<RefCell<Vec<RuleRow>>> = Rc::default();
    let ctx = Ctx {
        cfg: base.cfg.clone(),
        toast: base.toast.clone(),
        changed: {
            let (changed, live, cfg) = (base.changed.clone(), live.clone(), base.cfg.clone());
            Rc::new(move || {
                changed();
                refresh_rows(&live, &cfg);
            })
        },
    };

    let list = Dynamic::new(
        "Window Rules",
        "The first rule that fits a window applies. Open the app first and its app id and title can be picked from a list. A window that changes its title later is checked again for its tag, look and container",
    );

    let add_button = picker_button(
        "list-add-symbolic",
        "Add a Rule",
        "",
        Rc::new(|| {
            let mut all = vec![suggestion("", "Empty Rule", "Start from nothing")];
            all.extend(app_suggestions());
            all
        }),
        {
            let (list, ctx, live) = (list.clone(), ctx.clone(), live.clone());
            Rc::new(move |value: &str| add_rule(&list, &ctx, &live, value))
        },
    );
    list.group.set_header_suffix(Some(&add_button));
    fill_rules(&list, &ctx, &live);
    list.group
}

fn add_rule(list: &Dynamic, ctx: &Ctx, live: &Rc<RefCell<Vec<RuleRow>>>, app_id: &str) {
    let index = ctx.cfg.borrow_mut().add(&[], "window-rule", &[]);
    if !app_id.is_empty() {
        let node = format!("window-rule#{index}");
        ctx.cfg.borrow_mut().set_prop(
            &[node.as_str(), "match"],
            "app-id",
            Arg::Str(app_id.to_owned()),
        );
    }
    (ctx.changed)();
    let (list, ctx, live) = (list.clone(), ctx.clone(), live.clone());
    later(move || fill_rules(&list, &ctx, &live));
}

fn fill_rules(list: &Dynamic, ctx: &Ctx, live: &Rc<RefCell<Vec<RuleRow>>>) {
    list.clear();
    live.borrow_mut().clear();
    let count = ctx.cfg.borrow().count(&[], "window-rule");
    if count == 0 {
        let status = empty_state(
            "window-new-symbolic",
            "No Window Rules",
            "A rule decides where a window opens, how big it is, or how it behaves, for the windows it fits",
        );
        let button = gtk::Button::with_label("Add a Rule");
        button.set_halign(gtk::Align::Center);
        button.add_css_class("pill");
        button.add_css_class("suggested-action");
        {
            let (list, ctx, live) = (list.clone(), ctx.clone(), live.clone());
            button.connect_clicked(move |_| add_rule(&list, &ctx, &live, ""));
        }
        status.set_child(Some(&button));
        list.push(&status);
        return;
    }
    for i in 0..count {
        let node = format!("window-rule#{i}");
        let expander = adw::ExpanderRow::new();
        expander.set_use_markup(false);
        expander.add_prefix(&gtk::Image::from_icon_name("window-new-symbolic"));

        let conflict_row = adw::ActionRow::new();
        conflict_row.set_use_markup(false);
        conflict_row.set_title("These Settings Conflict");
        conflict_row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        conflict_row.add_css_class("error");
        conflict_row.set_visible(false);
        expander.add_row(&conflict_row);

        let root = vec![node.clone()];
        for section in pages::rule_sections() {
            let part = adw::ExpanderRow::new();
            part.set_use_markup(false);
            part.set_title(section.title);
            part.set_subtitle(section.subtitle);
            part.set_expanded(section.open);
            for field in &section.fields {
                part.add_row(&field_row(field, &root, ctx));
            }
            if section.any {
                part.add_row(&any_section(ctx, &node));
            }
            expander.add_row(&part);
        }

        let order_row = adw::ActionRow::new();
        order_row.set_title("Order and Removal");
        order_row.set_subtitle("A window gets the first rule that fits it");
        let up = flat_button("go-up-symbolic", "Move Up");
        let down = flat_button("go-down-symbolic", "Move Down");
        let remove = trash_button("Remove This Rule");
        up.set_sensitive(i > 0);
        down.set_sensitive(i + 1 < count);
        let refill = {
            let (ctx, list, live) = (ctx.clone(), list.clone(), live.clone());
            move || {
                (ctx.changed)();
                let (ctx, list, live) = (ctx.clone(), list.clone(), live.clone());
                later(move || fill_rules(&list, &ctx, &live));
            }
        };
        {
            let (ctx, refill) = (ctx.clone(), refill.clone());
            up.connect_clicked(move |_| {
                ctx.cfg.borrow_mut().swap(&[], "window-rule", i, i - 1);
                refill();
            });
        }
        {
            let (ctx, refill) = (ctx.clone(), refill.clone());
            down.connect_clicked(move |_| {
                ctx.cfg.borrow_mut().swap(&[], "window-rule", i, i + 1);
                refill();
            });
        }
        {
            let ctx = ctx.clone();
            remove.connect_clicked(move |_| {
                ctx.cfg
                    .borrow_mut()
                    .remove(&[format!("window-rule#{i}").as_str()]);
                refill();
            });
        }
        order_row.add_suffix(&up);
        order_row.add_suffix(&down);
        order_row.add_suffix(&remove);
        expander.add_row(&order_row);

        live.borrow_mut().push(RuleRow {
            expander: expander.clone(),
            conflict: conflict_row,
            node,
        });
        list.push(&expander);
    }
    refresh_rows(live, &ctx.cfg);
}
