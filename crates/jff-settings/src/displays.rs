//! The Displays page: a canvas where every display is a tile you can drag, a row of buttons to
//! pick one, and that display's settings underneath.
//!
//! Displays come from two places that are merged by connector name: what `wlr-randr` says is
//! connected, and the `output "NAME" { }` blocks of the config. A connected display with no
//! block uses jff's defaults and shows a Customize button, a block for a cable that isn't
//! plugged in shows as a dashed tile. Dragging a tile writes `position X Y`.

use crate::layout::{self, View};
use crate::pages;
use crate::widgets::{build_group_widgets, parse_mode_value, refs};
use crate::{lists, Ctx};
use adw::prelude::*;
use gtk4 as gtk;
use jff_settings_core::i18n::tr;
use jff_settings_core::{modes, trf, Arg, JffConfig};
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CANVAS_HEIGHT: i32 = 260;
/// How close an edge has to come to another one to snap to it, in screen pixels.
const SNAP_PX: f64 = 14.0;

/// One display as the canvas draws it, in desktop pixels.
#[derive(Clone)]
struct Item {
    name: String,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    caption: String,
    enabled: bool,
    connected: bool,
}

struct Tile {
    item: Item,
    widget: gtk::Box,
}

struct DragState {
    name: String,
    start: (i64, i64),
    size: (i64, i64),
    current: (i64, i64),
    others: Vec<(i64, i64, i64, i64)>,
    moved: bool,
}

struct Ui {
    ctx: Ctx,
    screens: RefCell<Vec<modes::Display>>,
    selected: RefCell<String>,
    canvas: gtk::Fixed,
    empty: gtk::Label,
    tiles: RefCell<Vec<Tile>>,
    /// Desktop to canvas pixels: `px = origin.0 + x * scale`, `py = origin.1 + y * scale`.
    xform: Cell<(f64, f64, f64)>,
    last_width: Cell<i32>,
    picker: gtk::Box,
    building: Cell<bool>,
    /// The selected display's settings, one box per tab of [`TABS`].
    details: [gtk::Box; 3],
    /// Name and model of the selected display, with the room it takes.
    info: adw::PreferencesGroup,
    size_row: adw::ActionRow,
    /// Reset or delete the selected display's block.
    block: gtk::Box,
    drag: RefCell<Option<DragState>>,
}

// config helpers

fn sub(root: &[String], key: &str) -> Vec<String> {
    let mut path = root.to_vec();
    path.push(key.to_owned());
    path
}

fn configured_names(cfg: &JffConfig) -> Vec<String> {
    let count = cfg.count(&["outputs"], "output");
    (0..count)
        .filter_map(|i| {
            let key = format!("output#{i}");
            match cfg.args(&["outputs", key.as_str()]).first() {
                Some(Arg::Str(name)) => Some(name.clone()),
                _ => None,
            }
        })
        .collect()
}

fn find_output(cfg: &JffConfig, name: &str) -> Option<Vec<String>> {
    let count = cfg.count(&["outputs"], "output");
    (0..count).find_map(|i| {
        let key = format!("output#{i}");
        match cfg.args(&["outputs", key.as_str()]).first() {
            Some(Arg::Str(found)) if found == name => Some(vec!["outputs".to_owned(), key]),
            _ => None,
        }
    })
}

/// The block of this display, written first if there is none.
fn ensure_output(cfg: &mut JffConfig, name: &str) -> Vec<String> {
    if let Some(root) = find_output(cfg, name) {
        return root;
    }
    let index = cfg.add(&["outputs"], "output", &[Arg::Str(name.to_owned())]);
    vec!["outputs".to_owned(), format!("output#{index}")]
}

fn escape(text: &str) -> String {
    gtk::glib::markup_escape_text(text).to_string()
}

/// Writes what `wlr-randr` reports for a display into its block (made first if there is none), so
/// adding a display to the config changes nothing about how it looks right now.
fn adopt(cfg: &mut JffConfig, d: &modes::Display) -> Vec<String> {
    let root = ensure_output(cfg, &d.name);
    if let Some((x, y)) = d.position {
        cfg.set_args(&refs(&sub(&root, "position")), &[Arg::Int(x), Arg::Int(y)]);
    }
    if let Some(m) = d.current() {
        cfg.set_str(
            &refs(&sub(&root, "mode")),
            &format!("{}x{}@{}", m.width, m.height, m.refresh),
        );
    }
    if d.scale > 0.0 && (d.scale - 1.0).abs() > 1e-6 {
        cfg.set_float(&refs(&sub(&root, "scale")), d.scale);
    }
    if !d.transform.is_empty() && d.transform != "normal" {
        cfg.set_str(&refs(&sub(&root, "transform")), &d.transform);
    }
    if !d.enabled {
        cfg.set_presence(&refs(&sub(&root, "off")), true);
    }
    root
}

/// Moves a rectangle so its edges meet those of the others when they are close.
fn snap(
    (x, y): (i64, i64),
    (w, h): (i64, i64),
    others: &[(i64, i64, i64, i64)],
    threshold: i64,
) -> (i64, i64) {
    let mut best_x = (threshold + 1, x);
    let mut best_y = (threshold + 1, y);
    for &(ox, oy, ow, oh) in others {
        for candidate in [ox + ow, ox - w, ox, ox + ow - w] {
            let distance = (candidate - x).abs();
            if distance < best_x.0 {
                best_x = (distance, candidate);
            }
        }
        for candidate in [oy + oh, oy - h, oy, oy + oh - h] {
            let distance = (candidate - y).abs();
            if distance < best_y.0 {
                best_y = (distance, candidate);
            }
        }
    }
    (best_x.1, best_y.1)
}

// page

/// Id, title and icon of the tabs right of the map.
pub const TABS: [(&str, &str, &str); 3] = [
    ("screen", "Screen", "video-display-symbolic"),
    ("color", "HDR and Color", "color-select-symbolic"),
    ("gaming", "Gaming", "applications-games-symbolic"),
];

pub fn view(base: &Ctx) -> View {
    // edits made on this page also redraw the canvas
    let redraw: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    let ctx = Ctx {
        cfg: base.cfg.clone(),
        toast: base.toast.clone(),
        changed: {
            let (changed, redraw) = (base.changed.clone(), redraw.clone());
            Rc::new(move || {
                changed();
                let f = redraw.borrow().clone();
                if let Some(f) = f {
                    f();
                }
            })
        },
    };

    let canvas = gtk::Fixed::new();
    canvas.set_hexpand(true);
    canvas.set_size_request(-1, CANVAS_HEIGHT);
    let empty = gtk::Label::new(Some(tr(
        "No displays found\nConnect one, or add it by its connector name below",
    )));
    empty.set_justify(gtk::Justification::Center);
    empty.add_css_class("dim-label");

    let picker = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    picker.add_css_class("linked");
    picker.set_halign(gtk::Align::Center);
    picker.set_margin_top(12);
    let details: [gtk::Box; 3] =
        std::array::from_fn(|_| gtk::Box::new(gtk::Orientation::Vertical, 24));
    let property = |title: &str| {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.add_css_class("property");
        row
    };
    let info = adw::PreferencesGroup::new();
    let size_row = property(tr("Size on the Desktop"));
    info.add(&size_row);
    let block = gtk::Box::new(gtk::Orientation::Vertical, 0);

    let ui = Rc::new(Ui {
        ctx: ctx.clone(),
        screens: RefCell::new(modes::list()),
        selected: RefCell::new(String::new()),
        canvas: canvas.clone(),
        empty,
        tiles: RefCell::new(Vec::new()),
        xform: Cell::new((0.0, 0.0, 1.0)),
        last_width: Cell::new(0),
        picker: picker.clone(),
        building: Cell::new(false),
        details: details.clone(),
        info: info.clone(),
        size_row,
        block: block.clone(),
        drag: RefCell::new(None),
    });
    {
        let weak = Rc::downgrade(&ui);
        *redraw.borrow_mut() = Some(Rc::new(move || {
            if let Some(ui) = weak.upgrade() {
                ui.relayout();
            }
        }));
    }

    // the canvas has no width until it is shown and when the window is resized
    {
        let weak = Rc::downgrade(&ui);
        canvas.add_tick_callback(move |widget, _| {
            if let Some(ui) = weak.upgrade() {
                if widget.width() != ui.last_width.get() {
                    ui.relayout();
                }
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    let drag = gtk::GestureDrag::new();
    drag.set_button(1);
    {
        let weak = Rc::downgrade(&ui);
        drag.connect_drag_begin(move |_, x, y| {
            if let Some(ui) = weak.upgrade() {
                ui.drag_begin(x, y);
            }
        });
    }
    {
        let weak = Rc::downgrade(&ui);
        drag.connect_drag_update(move |_, x, y| {
            if let Some(ui) = weak.upgrade() {
                ui.drag_update(x, y);
            }
        });
    }
    {
        let weak = Rc::downgrade(&ui);
        drag.connect_drag_end(move |_, x, y| {
            if let Some(ui) = weak.upgrade() {
                ui.drag_end(x, y);
            }
        });
    }
    canvas.add_controller(drag);

    let arrange = adw::PreferencesGroup::new();
    arrange.set_description(Some(tr(
        "Drag a display to move it, edges snap together. Click one to edit it",
    )));
    let refresh = lists::flat_button("view-refresh-symbolic", tr("Look for Displays Again"));
    {
        let weak = Rc::downgrade(&ui);
        refresh.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                *ui.screens.borrow_mut() = modes::list();
                ui.rebuild_all();
            }
        });
    }
    arrange.set_header_suffix(Some(&refresh));
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("display-canvas");
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.append(&canvas);
    arrange.add(&frame);
    arrange.add(&picker);

    let left = layout::column();
    left.append(&arrange);
    left.append(&info);
    left.append(&block);

    let stack = adw::ViewStack::new();
    stack.set_vhomogeneous(false);
    let shared = [Vec::new(), pages::color_groups(), pages::gaming_groups()];
    for (((id, title, icon), detail), groups) in TABS.iter().zip(&details).zip(shared) {
        let body = layout::column();
        body.append(detail);
        for group in build_group_widgets(&groups, &[], &ctx) {
            body.append(&group);
        }
        stack.add_titled_with_icon(&body, Some(id), tr(title), icon);
    }
    let right = layout::column();
    right.append(&layout::switcher(&stack));
    right.append(&stack);

    let columns = layout::split(&[left.clone(), right]);
    // the map takes what the rows leave
    columns.set_widget_name("");
    columns.set_homogeneous(false);
    let page = layout::scroller(&columns, 1400);

    let add_group = adw::PreferencesGroup::new();
    add_group.set_title(tr("Add a Display"));
    add_group.set_description(Some(tr(
        "For a display that isn't connected right now, like one on a dock",
    )));
    // displays wlr-randr lists that have no block in the config yet
    let found = adw::ActionRow::new();
    found.set_title(tr("Add a Connected Display"));
    found.set_subtitle(tr("Writes what it is doing right now, so nothing changes"));
    let found_list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    found_list.set_margin_top(6);
    found_list.set_margin_bottom(6);
    found_list.set_margin_start(6);
    found_list.set_margin_end(6);
    let found_popover = gtk::Popover::new();
    found_popover.set_child(Some(&found_list));
    {
        let (weak, list) = (Rc::downgrade(&ui), found_list.clone());
        // asks wlr-randr again every time it opens, so a display plugged in a moment ago is there
        found_popover.connect_show(move |popover| {
            if let Some(ui) = weak.upgrade() {
                ui.fill_addable(&list, popover);
            }
        });
    }
    let found_button = gtk::MenuButton::new();
    found_button.set_label(tr("Add…"));
    found_button.set_valign(gtk::Align::Center);
    found_button.add_css_class("suggested-action");
    found_button.set_popover(Some(&found_popover));
    found.add_suffix(&found_button);
    add_group.add(&found);

    let add = lists::entry(tr("Connector Name, for example DP-2"));
    {
        let weak = Rc::downgrade(&ui);
        add.connect_apply(move |row| {
            let Some(ui) = weak.upgrade() else { return };
            let name = row.text().trim().to_owned();
            if name.is_empty() {
                return;
            }
            {
                let mut cfg = ui.ctx.cfg.borrow_mut();
                ensure_output(&mut cfg, &name);
            }
            row.set_text("");
            (ui.ctx.changed)();
            *ui.selected.borrow_mut() = name;
            ui.rebuild_all();
        });
    }
    add_group.add(&add);
    left.append(&add_group);

    // Every callback above holds only a weak reference to `ui`, so without an owner it would be
    // dropped when this function returns: the canvas would stay empty and nothing would react.
    // The page keeps it alive for as long as the page itself lives.
    {
        let keep = ui.clone();
        page.connect_destroy(move |_| {
            let _ = &keep;
        });
    }

    ui.rebuild_all();
    View {
        widget: page.upcast(),
        tabs: Some(stack),
        splits: vec![columns],
    }
}

impl Ui {
    /// Connected displays first, then blocks of the config that name something else.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .screens
            .borrow()
            .iter()
            .map(|d| d.name.clone())
            .collect();
        for name in configured_names(&self.ctx.cfg.borrow()) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// Fills the popover with the connected displays that have no block in the config.
    fn fill_addable(self: &Rc<Self>, list: &gtk::Box, popover: &gtk::Popover) {
        *self.screens.borrow_mut() = modes::list();
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        let missing: Vec<modes::Display> = {
            let cfg = self.ctx.cfg.borrow();
            self.screens
                .borrow()
                .iter()
                .filter(|d| find_output(&cfg, &d.name).is_none())
                .cloned()
                .collect()
        };
        if missing.is_empty() {
            let text = if self.screens.borrow().is_empty() {
                tr("wlr-randr didn't list any display")
            } else {
                tr("Every connected display is already in the config")
            };
            let label = gtk::Label::new(Some(text));
            label.add_css_class("dim-label");
            label.set_margin_top(6);
            label.set_margin_bottom(6);
            label.set_margin_start(6);
            label.set_margin_end(6);
            list.append(&label);
            return;
        }
        for d in missing {
            let button = gtk::Button::new();
            button.add_css_class("flat");
            let text = if d.description.is_empty() {
                d.name.clone()
            } else {
                format!("{}\n{}", d.name, d.description)
            };
            let label = gtk::Label::new(Some(&text));
            label.set_xalign(0.0);
            button.set_child(Some(&label));
            let (weak, popover) = (Rc::downgrade(self), popover.clone());
            button.connect_clicked(move |_| {
                popover.popdown();
                let Some(ui) = weak.upgrade() else { return };
                {
                    let mut cfg = ui.ctx.cfg.borrow_mut();
                    adopt(&mut cfg, &d);
                }
                *ui.selected.borrow_mut() = d.name.clone();
                (ui.ctx.changed)();
                lists::later(move || ui.rebuild_all());
            });
            list.append(&button);
        }
    }

    fn rebuild_all(self: &Rc<Self>) {
        let names = self.names();
        {
            let mut selected = self.selected.borrow_mut();
            if !names.contains(&selected) {
                *selected = names.first().cloned().unwrap_or_default();
            }
        }
        self.rebuild_picker(&names);
        self.relayout();
        self.rebuild_details();
    }

    fn select(self: &Rc<Self>, name: &str) {
        if *self.selected.borrow() == name {
            return;
        }
        *self.selected.borrow_mut() = name.to_owned();
        self.sync_picker();
        self.relayout();
        self.rebuild_details();
    }

    // picker

    fn rebuild_picker(self: &Rc<Self>, names: &[String]) {
        while let Some(child) = self.picker.first_child() {
            self.picker.remove(&child);
        }
        self.building.set(true);
        let selected = self.selected.borrow().clone();
        let mut first: Option<gtk::ToggleButton> = None;
        for name in names {
            let button = gtk::ToggleButton::with_label(name);
            match &first {
                Some(leader) => button.set_group(Some(leader)),
                None => first = Some(button.clone()),
            }
            button.set_active(*name == selected);
            let (weak, name) = (Rc::downgrade(self), name.clone());
            button.connect_toggled(move |b| {
                if !b.is_active() {
                    return;
                }
                let (weak, name) = (weak.clone(), name.clone());
                // the details are rebuilt, and that must not happen inside this handler
                lists::later(move || {
                    if let Some(ui) = weak.upgrade() {
                        if !ui.building.get() {
                            ui.select(&name);
                        }
                    }
                });
            });
            self.picker.append(&button);
        }
        self.building.set(false);
        self.picker.set_visible(names.len() > 1);
    }

    fn sync_picker(&self) {
        let selected = self.selected.borrow().clone();
        self.building.set(true);
        let mut child = self.picker.first_child();
        while let Some(widget) = child {
            if let Some(button) = widget.downcast_ref::<gtk::ToggleButton>() {
                button.set_active(button.label().as_deref() == Some(selected.as_str()));
            }
            child = widget.next_sibling();
        }
        self.building.set(false);
    }

    // canvas

    fn items(&self) -> Vec<Item> {
        let cfg = self.ctx.cfg.borrow();
        let screens = self.screens.borrow();
        let mut names: Vec<String> = screens.iter().map(|d| d.name.clone()).collect();
        for name in configured_names(&cfg) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let mut items = Vec::new();
        let mut next_x = 0i64;
        for name in names {
            let detected = screens.iter().find(|d| d.name == name);
            let root = find_output(&cfg, &name);
            let read = |key: &str| root.as_ref().map(|r| sub(r, key));
            let cfg_mode = read("mode")
                .and_then(|p| cfg.get_str(&refs(&p)))
                .and_then(|v| parse_mode_value(&v));
            let (mode_w, mode_h, refresh) = match cfg_mode {
                Some(m) => (m.width, m.height, Some(m.refresh)),
                None => {
                    let pick = if root.is_some() {
                        detected.and_then(|d| d.preferred().or_else(|| d.current()))
                    } else {
                        detected.and_then(|d| d.current().or_else(|| d.preferred()))
                    };
                    match pick {
                        Some(m) => (m.width, m.height, Some(m.refresh)),
                        None => (1920, 1080, None),
                    }
                }
            };
            let transform = if root.is_some() {
                read("transform")
                    .and_then(|p| cfg.get_str(&refs(&p)))
                    .unwrap_or_else(|| "normal".to_owned())
            } else {
                detected.map_or_else(|| "normal".to_owned(), |d| d.transform.clone())
            };
            let turned = matches!(
                transform.as_str(),
                "90" | "270" | "flipped-90" | "flipped-270"
            );
            let scale = if root.is_some() {
                read("scale")
                    .and_then(|p| cfg.get_float(&refs(&p)))
                    .unwrap_or(1.0)
            } else {
                detected.map_or(1.0, |d| d.scale)
            };
            let scale = if scale > 0.0 { scale } else { 1.0 };
            let (pw, ph) = if turned {
                (mode_h, mode_w)
            } else {
                (mode_w, mode_h)
            };
            let w = ((pw as f64) / scale).round() as i64;
            let h = ((ph as f64) / scale).round() as i64;
            let position = read("position")
                .and_then(|p| match cfg.args(&refs(&p)).as_slice() {
                    [Arg::Int(x), Arg::Int(y)] => Some((*x, *y)),
                    _ => None,
                })
                .or_else(|| detected.and_then(|d| d.position));
            let (x, y) = position.unwrap_or((next_x, 0));
            next_x = next_x.max(x + w);
            let enabled = match &root {
                Some(r) => !cfg.has(&refs(&sub(r, "off"))),
                None => detected.is_none_or(|d| d.enabled),
            };
            let caption = if !enabled {
                tr("Off").to_owned()
            } else if detected.is_none() {
                tr("Not connected").to_owned()
            } else {
                let mut text = format!("{mode_w} × {mode_h}");
                if let Some(r) = refresh {
                    text.push_str(&format!(" · {r} Hz"));
                }
                text
            };
            items.push(Item {
                name,
                x,
                y,
                w,
                h,
                caption,
                enabled,
                connected: detected.is_some(),
            });
        }
        items
    }

    fn make_tile(&self, item: &Item, selected: bool, width: f64, height: f64) -> gtk::Box {
        let tile = gtk::Box::new(gtk::Orientation::Vertical, 2);
        tile.add_css_class("display-tile");
        if selected {
            tile.add_css_class("selected");
        }
        if !item.enabled {
            tile.add_css_class("off");
        }
        if !item.connected {
            tile.add_css_class("disconnected");
        }
        tile.set_size_request(width.max(24.0) as i32, height.max(18.0) as i32);
        tile.set_overflow(gtk::Overflow::Hidden);
        let roomy = height >= 54.0 && width >= 96.0;
        let title = gtk::Label::new(Some(&item.name));
        title.add_css_class("heading");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_vexpand(true);
        title.set_valign(if roomy {
            gtk::Align::End
        } else {
            gtk::Align::Center
        });
        tile.append(&title);
        if roomy {
            let caption = gtk::Label::new(Some(&item.caption));
            caption.add_css_class("caption");
            caption.add_css_class("dim-label");
            caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
            caption.set_vexpand(true);
            caption.set_valign(gtk::Align::Start);
            tile.append(&caption);
        }
        tile.set_tooltip_text(Some(&format!("{} · {}", item.name, item.caption)));
        tile
    }

    fn show_info(&self, items: &[Item]) {
        let name = self.selected.borrow().clone();
        let item = items.iter().find(|i| i.name == name);
        self.info.set_visible(item.is_some());
        let Some(item) = item else { return };
        let screens = self.screens.borrow();
        let detected = screens.iter().find(|d| d.name == name);
        let model = match detected {
            Some(d) if !d.description.is_empty() => d.description.clone(),
            Some(_) => tr("Connected").to_owned(),
            None => tr("Not connected right now").to_owned(),
        };
        self.info.set_title(&escape(&item.name));
        self.info.set_description(Some(&escape(&model)));
        self.size_row
            .set_subtitle(&format!("{} × {}", item.w, item.h));
    }

    fn relayout(self: &Rc<Self>) {
        let width = self.canvas.width();
        if width <= 0 {
            return;
        }
        self.last_width.set(width);
        while let Some(child) = self.canvas.first_child() {
            self.canvas.remove(&child);
        }
        self.tiles.borrow_mut().clear();

        let items = self.items();
        self.show_info(&items);
        if items.is_empty() {
            self.empty.set_size_request(width, CANVAS_HEIGHT);
            self.canvas.put(&self.empty, 0.0, 0.0);
            return;
        }
        let min_x = items.iter().map(|i| i.x).min().unwrap_or(0);
        let max_x = items.iter().map(|i| i.x + i.w).max().unwrap_or(1);
        let min_y = items.iter().map(|i| i.y).min().unwrap_or(0);
        let max_y = items.iter().map(|i| i.y + i.h).max().unwrap_or(1);
        let (span_x, span_y) = (
            ((max_x - min_x).max(1)) as f64,
            ((max_y - min_y).max(1)) as f64,
        );
        // room around the displays so one can be dragged to any side
        let pad_x = (span_x * 0.25).max(300.0);
        let pad_y = (span_y * 0.35).max(200.0);
        let scale = (f64::from(width) / (span_x + 2.0 * pad_x))
            .min(f64::from(CANVAS_HEIGHT) / (span_y + 2.0 * pad_y));
        let origin_x = (f64::from(width) - span_x * scale) / 2.0 - (min_x as f64) * scale;
        let origin_y = (f64::from(CANVAS_HEIGHT) - span_y * scale) / 2.0 - (min_y as f64) * scale;
        self.xform.set((origin_x, origin_y, scale));

        let selected = self.selected.borrow().clone();
        let mut tiles = self.tiles.borrow_mut();
        for item in items {
            let widget = self.make_tile(
                &item,
                item.name == selected,
                item.w as f64 * scale,
                item.h as f64 * scale,
            );
            self.canvas.put(
                &widget,
                origin_x + item.x as f64 * scale,
                origin_y + item.y as f64 * scale,
            );
            tiles.push(Tile { item, widget });
        }
    }

    // dragging

    fn drag_begin(self: &Rc<Self>, x: f64, y: f64) {
        let (origin_x, origin_y, scale) = self.xform.get();
        let hit = {
            let tiles = self.tiles.borrow();
            // the last one is drawn on top
            tiles
                .iter()
                .rev()
                .find(|t| {
                    let left = origin_x + t.item.x as f64 * scale;
                    let top = origin_y + t.item.y as f64 * scale;
                    x >= left
                        && x <= left + t.item.w as f64 * scale
                        && y >= top
                        && y <= top + t.item.h as f64 * scale
                })
                .map(|t| t.item.clone())
        };
        let Some(item) = hit else {
            *self.drag.borrow_mut() = None;
            return;
        };
        self.select(&item.name);
        let others = self
            .tiles
            .borrow()
            .iter()
            .filter(|t| t.item.name != item.name)
            .map(|t| (t.item.x, t.item.y, t.item.w, t.item.h))
            .collect();
        *self.drag.borrow_mut() = Some(DragState {
            name: item.name,
            start: (item.x, item.y),
            size: (item.w, item.h),
            current: (item.x, item.y),
            others,
            moved: false,
        });
    }

    fn drag_update(&self, offset_x: f64, offset_y: f64) {
        let (origin_x, origin_y, scale) = self.xform.get();
        let mut drag = self.drag.borrow_mut();
        let Some(state) = drag.as_mut() else { return };
        if offset_x.abs() > 3.0 || offset_y.abs() > 3.0 {
            state.moved = true;
        }
        let x = state.start.0 + (offset_x / scale).round() as i64;
        let y = state.start.1 + (offset_y / scale).round() as i64;
        let threshold = (SNAP_PX / scale).round() as i64;
        state.current = snap((x, y), state.size, &state.others, threshold);
        let tiles = self.tiles.borrow();
        if let Some(tile) = tiles.iter().find(|t| t.item.name == state.name) {
            self.canvas.move_(
                &tile.widget,
                origin_x + state.current.0 as f64 * scale,
                origin_y + state.current.1 as f64 * scale,
            );
        }
    }

    fn drag_end(self: &Rc<Self>, _offset_x: f64, _offset_y: f64) {
        let Some(state) = self.drag.borrow_mut().take() else {
            return;
        };
        if !state.moved || state.current == state.start {
            return;
        }
        {
            let mut cfg = self.ctx.cfg.borrow_mut();
            let root = ensure_output(&mut cfg, &state.name);
            cfg.set_args(
                &refs(&sub(&root, "position")),
                &[Arg::Int(state.current.0), Arg::Int(state.current.1)],
            );
        }
        (self.ctx.changed)();
        self.rebuild_details();
    }

    // settings of the selected display

    fn rebuild_details(self: &Rc<Self>) {
        for holder in self.details.iter().chain([&self.block]) {
            while let Some(child) = holder.first_child() {
                holder.remove(&child);
            }
        }
        let name = self.selected.borrow().clone();
        if name.is_empty() {
            return;
        }
        let detected = self
            .screens
            .borrow()
            .iter()
            .find(|d| d.name == name)
            .cloned();
        let root = find_output(&self.ctx.cfg.borrow(), &name);

        let Some(root) = root else {
            for holder in &self.details {
                holder.append(&self.defaults_group(&name, detected.as_ref()));
            }
            return;
        };

        let titles: [&[&str]; 3] = [
            &["Display", "Position"],
            &["HDR", "Picture", "Color"],
            &["Games on This Display"],
        ];
        for (holder, titles) in self.details.iter().zip(titles) {
            let groups = pages::only(pages::output_groups(), titles);
            for group in build_group_widgets(&groups, &root, &self.ctx) {
                holder.append(&group);
            }
        }

        let connected = detected.is_some();
        let reset = adw::PreferencesGroup::new();
        let row = adw::ActionRow::new();
        let button;
        if connected {
            row.set_title(tr("Reset This Display"));
            row.set_subtitle(tr(
                "Removes its custom settings, jff goes back to its defaults",
            ));
            button = gtk::Button::with_label(tr("Reset"));
        } else {
            row.set_title(tr("Delete This Display"));
            row.set_subtitle(tr(
                "It isn't connected. Removes its settings from the config for good",
            ));
            button = gtk::Button::with_label(tr("Delete…"));
        }
        button.set_valign(gtk::Align::Center);
        button.add_css_class("destructive-action");
        {
            let (weak, root, name) = (Rc::downgrade(self), root.clone(), name.clone());
            button.connect_clicked(move |b| {
                let Some(ui) = weak.upgrade() else { return };
                if connected {
                    ui.remove_output(&root);
                } else {
                    ui.confirm_delete(b, &name, root.clone());
                }
            });
        }
        row.add_suffix(&button);
        reset.add(&row);
        self.block.append(&reset);
    }

    /// Takes the block out of the config and redraws everything.
    fn remove_output(self: &Rc<Self>, root: &[String]) {
        self.ctx.cfg.borrow_mut().remove(&refs(root));
        (self.ctx.changed)();
        // the button that was clicked is part of what gets rebuilt
        let ui = self.clone();
        lists::later(move || ui.rebuild_all());
    }

    /// Asks "are you sure" in a dialog before the display is deleted.
    fn confirm_delete(self: &Rc<Self>, button: &gtk::Button, name: &str, root: Vec<String>) {
        let window = button.root().and_then(|r| r.downcast::<gtk::Window>().ok());
        let dialog = adw::MessageDialog::new(
            window.as_ref(),
            Some(&trf!("Delete {name}?", name = name)),
            Some(tr(
                "Its settings are removed from the config. This can't be undone.",
            )),
        );
        dialog.add_responses(&[("cancel", tr("Cancel")), ("delete", tr("Delete"))]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if response != "delete" {
                return;
            }
            if let Some(ui) = weak.upgrade() {
                ui.remove_output(&root);
            }
        });
        dialog.present();
    }

    /// What a connected display with no block of its own shows.
    fn defaults_group(
        self: &Rc<Self>,
        name: &str,
        detected: Option<&modes::Display>,
    ) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::new();
        group.set_title(tr("Using the Defaults"));

        let property = |title: &str, value: &str| {
            let row = adw::ActionRow::new();
            row.set_title(title);
            row.set_subtitle(value);
            row.set_use_markup(false);
            row.add_css_class("property");
            row
        };
        if let Some(d) = detected {
            if let Some(m) = d.current() {
                group.add(&property(
                    tr("Current Mode"),
                    &trf!(
                        "{w} × {h} at {rate} Hz",
                        w = m.width,
                        h = m.height,
                        rate = m.refresh
                    ),
                ));
            }
            if let Some((x, y)) = d.position {
                group.add(&property(tr("Position"), &format!("{x}, {y}")));
            }
        }

        // a connected display is never deleted, but it can be switched off without customizing it
        if let Some(d) = detected {
            let off = adw::SwitchRow::new();
            off.set_title(tr("Turn Off This Display"));
            off.set_subtitle(tr(
                "It stays connected but shows nothing. This also adds it to the config",
            ));
            off.set_active(!d.enabled);
            let (weak, d) = (Rc::downgrade(self), d.clone());
            off.connect_active_notify(move |r| {
                let Some(ui) = weak.upgrade() else { return };
                let on = r.is_active();
                {
                    let mut cfg = ui.ctx.cfg.borrow_mut();
                    let root = adopt(&mut cfg, &d);
                    cfg.set_presence(&refs(&sub(&root, "off")), on);
                }
                (ui.ctx.changed)();
                lists::later(move || ui.rebuild_all());
            });
            group.add(&off);
        }

        let row = adw::ActionRow::new();
        row.set_title(tr("Using Defaults"));
        row.set_subtitle(tr("jff picks the resolution and the position by itself"));
        let button = gtk::Button::with_label(tr("Customize"));
        button.set_valign(gtk::Align::Center);
        button.add_css_class("suggested-action");
        {
            let (weak, name) = (Rc::downgrade(self), name.to_owned());
            let position = detected.and_then(|d| d.position);
            button.connect_clicked(move |_| {
                let Some(ui) = weak.upgrade() else { return };
                {
                    let mut cfg = ui.ctx.cfg.borrow_mut();
                    let root = ensure_output(&mut cfg, &name);
                    // start from where it is now, so nothing moves
                    if let Some((x, y)) = position {
                        cfg.set_args(&refs(&sub(&root, "position")), &[Arg::Int(x), Arg::Int(y)]);
                    }
                }
                (ui.ctx.changed)();
                lists::later(move || ui.rebuild_all());
            });
        }
        row.add_suffix(&button);
        group.add(&row);
        group
    }
}

#[cfg(test)]
mod tests {
    use super::snap;

    #[test]
    fn snaps_to_the_right_edge_of_a_neighbour() {
        let others = [(0, 0, 1920, 1080)];
        assert_eq!(snap((1930, 5), (1280, 720), &others, 20), (1920, 0));
    }

    #[test]
    fn leaves_a_far_display_alone() {
        let others = [(0, 0, 1920, 1080)];
        assert_eq!(snap((5000, 4000), (1280, 720), &others, 20), (5000, 4000));
    }

    #[test]
    fn aligns_bottoms_and_left_sides() {
        let others = [(0, 0, 1920, 1080)];
        assert_eq!(snap((8, 372), (1280, 720), &others, 20), (0, 360));
    }
}
