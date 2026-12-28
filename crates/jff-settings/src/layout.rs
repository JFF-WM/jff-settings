//! A page is a strip of tabs, and under it blocks in one or two columns.

use adw::prelude::*;
use gtk4 as gtk;
use libadwaita as adw;

use crate::pages::{self, Section, Tab};
use crate::widgets::build_group_widgets;
use crate::{extras, keyboard, lists, rules, Ctx};
use jff_settings_core::i18n::tr;

pub struct View {
    pub widget: gtk::Widget,
    /// None for a page with nothing to switch between.
    pub tabs: Option<adw::ViewStack>,
    /// Boxes that stack their columns in a narrow window.
    pub splits: Vec<gtk::Box>,
}

pub fn column() -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 24);
    column.set_hexpand(true);
    column.set_valign(gtk::Align::Start);
    column
}

pub fn split(columns: &[gtk::Box]) -> gtk::Box {
    let split = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    // marked so set_narrow can put it back
    if columns.len() > 1 {
        split.set_widget_name("even");
        split.set_homogeneous(true);
    }
    for column in columns {
        split.append(column);
    }
    split
}

pub fn set_narrow(split: &gtk::Box, narrow: bool) {
    split.set_orientation(if narrow {
        gtk::Orientation::Vertical
    } else {
        gtk::Orientation::Horizontal
    });
    // stacked columns keep their own heights
    split.set_homogeneous(!narrow && split.widget_name() == "even");
}

pub fn scroller(child: &impl IsA<gtk::Widget>, width: i32) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::new();
    clamp.set_maximum_size(width);
    clamp.set_tightening_threshold(width);
    clamp.set_child(Some(child));
    clamp.set_margin_top(18);
    clamp.set_margin_bottom(24);
    clamp.set_margin_start(18);
    clamp.set_margin_end(18);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_vexpand(true);
    // natural heights, or an empty list's placeholder is squeezed when columns stack
    let viewport = gtk::Viewport::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    viewport.set_vscroll_policy(gtk::ScrollablePolicy::Natural);
    viewport.set_scroll_to_focus(true);
    viewport.set_child(Some(&clamp));
    scroll.set_child(Some(&viewport));
    scroll
}

/// The strip that switches the tabs of a stack, each with its icon.
pub fn switcher(stack: &adw::ViewStack) -> adw::ViewSwitcher {
    let switcher = adw::ViewSwitcher::new();
    switcher.set_policy(adw::ViewSwitcherPolicy::Wide);
    switcher.set_stack(Some(stack));
    switcher.set_halign(gtk::Align::Center);
    switcher
}

fn groups(section: &Section, ctx: &Ctx) -> Vec<adw::PreferencesGroup> {
    match section {
        Section::Rows(groups) => build_group_widgets(groups, &[], ctx),
        Section::At(root, groups) => {
            let root: Vec<String> = root.iter().map(|s| (*s).to_owned()).collect();
            build_group_widgets(groups, &root, ctx)
        }
        Section::Layouts => keyboard::groups(ctx),
        Section::TapHold => extras::tap_hold_groups(ctx),
        Section::Devices => lists::device_groups(ctx),
        Section::Touchscreen => vec![extras::touchscreen_group(ctx)],
        Section::Templates => vec![extras::template_group(ctx)],
        Section::ContainerRules => vec![lists::container_rules_group(ctx)],
        Section::LayoutRules => vec![lists::layout_rules_group(ctx)],
        Section::Rules => vec![rules::rules_group(ctx)],
        Section::HiddenLayers => vec![lists::hidden_layers_group(ctx)],
        Section::Binds => lists::binds_groups(ctx),
    }
}

fn tab_body(tab: &Tab, ctx: &Ctx) -> (gtk::ScrolledWindow, gtk::Box) {
    let columns: Vec<gtk::Box> = tab
        .columns
        .iter()
        .map(|sections| {
            let column = column();
            for section in sections {
                for group in groups(section, ctx) {
                    column.append(&group);
                }
            }
            column
        })
        .collect();
    let width = if columns.len() > 1 { 1400 } else { 900 };
    let split = split(&columns);
    (scroller(&split, width), split)
}

pub fn tabbed(tabs: &[pages::Tab], ctx: &Ctx) -> View {
    let stack = adw::ViewStack::new();
    stack.set_vexpand(true);
    let mut splits = Vec::new();
    for tab in tabs {
        let (body, split) = tab_body(tab, ctx);
        stack.add_titled_with_icon(&body, Some(tab.id), tr(tab.title), tab.icon);
        splits.push(split);
    }
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    if tabs.len() > 1 {
        let strip = switcher(&stack);
        strip.set_margin_top(12);
        page.append(&strip);
    }
    page.append(&stack);
    View {
        widget: page.upcast(),
        tabs: (tabs.len() > 1).then_some(stack),
        splits,
    }
}
