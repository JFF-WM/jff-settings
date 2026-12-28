mod displays;
mod extras;
mod keyboard;
mod layout;
mod lists;
mod pages;
mod rules;
#[cfg(test)]
mod texts;
mod widgets;

use layout::View;

use adw::prelude::*;
use gtk4 as gtk;
use jff_settings_core::i18n::{self, tr};
use jff_settings_core::{trf, JffConfig};
use libadwaita as adw;
use pages::Body;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const APP_ID: &str = "dev.jff.Settings";
const TITLE: &str = "jff Settings";

/// Everything a row needs to edit the config. Cheap to clone, it's all Rc inside.
#[derive(Clone)]
pub(crate) struct Ctx {
    pub(crate) cfg: Rc<RefCell<JffConfig>>,
    /// Call after every edit, it queues a save.
    pub(crate) changed: Rc<dyn Fn()>,
    pub(crate) toast: Rc<dyn Fn(String)>,
}

/// Icon and badge color of a page in the sidebar.
fn icon(page_id: &str) -> (&'static str, &'static str) {
    match page_id {
        "displays" => ("video-display-symbolic", "badge-blue"),
        "input" => ("input-keyboard-symbolic", "badge-slate"),
        "appearance" => ("preferences-desktop-appearance-symbolic", "badge-purple"),
        "windows" => ("view-dual-symbolic", "badge-teal"),
        "navigation" => ("view-grid-symbolic", "badge-orange"),
        "shortcuts" => (
            "preferences-desktop-keyboard-shortcuts-symbolic",
            "badge-orange",
        ),
        "system" => ("preferences-system-symbolic", "badge-red"),
        _ => ("preferences-system-symbolic", "badge-slate"),
    }
}

/// The sidebar heading that starts above a page.
fn heading(page_id: &str) -> Option<&'static str> {
    match page_id {
        "displays" => Some("Devices"),
        "appearance" => Some("Desktop"),
        "system" => Some("Computer"),
        _ => None,
    }
}

const CSS: &str = "
.page-badge {
    min-width: 24px;
    min-height: 24px;
    border-radius: 7px;
    color: white;
    box-shadow: inset 0 -1px 0 alpha(black, 0.18), 0 1px 2px alpha(black, 0.25);
}
.badge-blue   { background-image: linear-gradient(135deg, #62a0ea, #1c71d8); }
.badge-purple { background-image: linear-gradient(135deg, #c061cb, #813d9c); }
.badge-teal   { background-image: linear-gradient(135deg, #5bc8af, #1a8d9e); }
.badge-slate  { background-image: linear-gradient(135deg, #9a9996, #5e5c64); }
.badge-orange { background-image: linear-gradient(135deg, #ffa348, #e66100); }
.badge-red    { background-image: linear-gradient(135deg, #ff7b63, #c01c28); }

.display-canvas {
    border-radius: 14px;
    background-color: alpha(@accent_bg_color, 0.07);
    background-image: radial-gradient(circle, alpha(currentColor, 0.16) 1px, transparent 1.5px);
    background-size: 18px 18px;
    border: 1px solid alpha(currentColor, 0.12);
}
.display-tile {
    padding: 4px 8px;
    border-radius: 9px;
    background-color: @card_bg_color;
    border: 2px solid alpha(currentColor, 0.22);
    box-shadow: 0 3px 10px alpha(black, 0.22);
    transition: border-color 150ms ease, background-color 150ms ease;
}
.display-tile.selected {
    border-color: @accent_bg_color;
    background-color: mix(@card_bg_color, @accent_bg_color, 0.22);
}
.display-tile.off { opacity: 0.55; }
.display-tile.disconnected { border-style: dashed; opacity: 0.7; }

.applied { color: @success_color; font-weight: 600; }
.page-title { font-size: 1.3em; font-weight: 800; }
.nav-heading { font-size: 0.8em; font-weight: 800; padding: 10px 10px 2px; }

";

const DARK_CSS: &str = "
@define-color window_bg_color #1d1d21;
@define-color headerbar_bg_color #1d1d21;
@define-color sidebar_bg_color #27272c;
@define-color card_bg_color #2b2b30;
@define-color popover_bg_color #303036;
@define-color dialog_bg_color #2b2b30;
";

fn add_css(css: &str) -> gtk::CssProvider {
    let provider = gtk::CssProvider::new();
    #[allow(deprecated)]
    provider.load_from_data(css);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    provider
}

fn load_css() {
    add_css(CSS);
    // dark unless the desktop asks for light, with its own greys
    let style = adw::StyleManager::default();
    style.set_color_scheme(adw::ColorScheme::PreferDark);
    let greys: Rc<RefCell<Option<gtk::CssProvider>>> = Rc::default();
    let apply = move |style: &adw::StyleManager| {
        if let (Some(old), Some(display)) =
            (greys.borrow_mut().take(), gtk::gdk::Display::default())
        {
            gtk::style_context_remove_provider_for_display(&display, &old);
        }
        if style.is_dark() {
            *greys.borrow_mut() = Some(add_css(DARK_CSS));
        }
    };
    apply(&style);
    style.connect_dark_notify(apply);
}

fn main() -> gtk::glib::ExitCode {
    i18n::init();
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| load_css());
    app.connect_activate(build_ui);
    app.run()
}

/// The first lines of an error in the banner, in one line.
fn show_error(banner: &adw::Banner, text: &str) {
    let short: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(3)
        .collect();
    banner.set_title(&short.join(" · "));
    banner.set_revealed(true);
}

/// Asks whether to split a single config.kdl into the files of `cfg/`. `jff-settings` works on a
/// single file too, so "Not Now" and "Keep One File" lose nothing.
fn offer_split(
    window: &adw::ApplicationWindow,
    cfg: Rc<RefCell<JffConfig>>,
    toast: Rc<dyn Fn(String)>,
    banner: adw::Banner,
) {
    if !cfg.borrow().can_split() {
        toast(
            tr("The config is already split into several files, or there is nothing in it yet")
                .to_owned(),
        );
        return;
    }
    let dialog = adw::MessageDialog::new(
        Some(window),
        Some(tr("Split the Configuration Into Several Files?")),
        Some(
            tr("Every kind of setting gets a file of its own in the cfg folder next to config.kdl: rules.kdl, keybinds.kdl, display.kdl and so on. config.kdl then only says include for each of them. jff behaves the same, and jff-settings writes each new setting to the file made for it.\n\nA copy of your current file is kept as config.kdl.pre-split.bak."),
        ),
    );
    dialog.add_responses(&[
        ("later", tr("Not Now")),
        ("never", tr("Keep One File")),
        ("split", tr("Split Into Files")),
    ]);
    dialog.set_response_appearance("split", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("split"));
    dialog.set_close_response("later");
    dialog.connect_response(None, move |_, response| match response {
        "split" => {
            let result = cfg.borrow_mut().migrate_to_split();
            match result {
                Ok(files) => {
                    banner.set_revealed(false);
                    toast(trf!(
                        "Split into {count} files in the cfg folder",
                        count = files.len()
                    ));
                }
                Err(e) => show_error(
                    &banner,
                    &trf!("Couldn't split the config: {error}", error = e),
                ),
            }
        }
        "never" => cfg.borrow().decline_split(),
        _ => {}
    });
    dialog.present();
}

fn build_ui(app: &adw::Application) {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(tr(TITLE))
        .default_width(1280)
        .default_height(800)
        .width_request(360)
        .height_request(300)
        .build();

    let cfg = match JffConfig::load() {
        Ok(cfg) => cfg,
        Err(e) => {
            // better to stop here than edit a file we couldn't read
            let status = adw::StatusPage::builder()
                .icon_name("dialog-warning-symbolic")
                .title(tr("Can't Read the jff Config"))
                .description(gtk::glib::markup_escape_text(&e.to_string()).as_str())
                .build();
            let view = adw::ToolbarView::new();
            view.add_top_bar(&adw::HeaderBar::new());
            view.set_content(Some(&status));
            window.set_content(Some(&view));
            window.present();
            return;
        }
    };

    let banner = adw::Banner::new("");
    banner.set_use_markup(false);
    banner.set_button_label(Some(tr("Dismiss")));
    banner.connect_button_clicked(|b| b.set_revealed(false));
    if cfg.is_new() {
        banner.set_title(&trf!(
            "No config yet. The first change creates {file}",
            file = cfg.path().display()
        ));
        banner.set_revealed(true);
    }
    let config_path = cfg.path().to_path_buf();
    let cfg = Rc::new(RefCell::new(cfg));
    let toasts = adw::ToastOverlay::new();

    // stays in the header once something was saved, with the way back next to it
    let applied = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    applied.add_css_class("applied");
    applied.append(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
    applied.append(&gtk::Label::new(Some(tr("Saved and applied"))));
    applied.set_visible(false);
    let undo = gtk::Button::with_label(tr("Undo"));
    undo.set_tooltip_text(Some(tr("Take Back the Last Change (Ctrl+Z)")));
    undo.set_sensitive(false);

    // saves go out half a second after the last edit, so typing in a field doesn't write
    // the file on every keystroke. jff watches it, a good save applies right away
    let pending: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));
    let save_now: Rc<dyn Fn()> = {
        let cfg = cfg.clone();
        let banner = banner.clone();
        let (applied, undo) = (applied.clone(), undo.clone());
        Rc::new(move || {
            let result = cfg.borrow_mut().save();
            match result {
                Ok(()) => {
                    banner.set_revealed(false);
                    undo.set_sensitive(cfg.borrow().can_undo());
                    applied.set_visible(cfg.borrow().can_undo());
                }
                Err(e) => {
                    applied.set_visible(false);
                    // a banner stays until the next good save: a toast is gone before it is read
                    show_error(
                        &banner,
                        &trf!("Not applied, jff refused the config: {error}", error = e),
                    );
                }
            }
        })
    };
    let ctx = Ctx {
        cfg: cfg.clone(),
        toast: {
            let toasts = toasts.clone();
            Rc::new(move |message: String| {
                let toast = adw::Toast::new(&message);
                toast.set_timeout(6);
                toasts.add_toast(toast);
            })
        },
        changed: {
            let pending = pending.clone();
            let save_now = save_now.clone();
            Rc::new(move || {
                if let Some(id) = pending.borrow_mut().take() {
                    id.remove();
                }
                let pending_inner = pending.clone();
                let save_now = save_now.clone();
                let id = gtk::glib::timeout_add_local_once(
                    std::time::Duration::from_millis(500),
                    move || {
                        // already fired, forget the id or it gets removed a second time
                        pending_inner.borrow_mut().take();
                        save_now();
                    },
                );
                *pending.borrow_mut() = Some(id);
            })
        },
    };

    // pages

    let pages = Rc::new(pages::build());
    let stack = gtk::Stack::new();
    stack.set_vexpand(true);
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(150);
    let views: Rc<RefCell<Vec<View>>> = Rc::default();
    let narrow = Rc::new(Cell::new(false));
    // also how the pages catch up after an undo
    let fill: Rc<dyn Fn()> = {
        let (pages, stack, views) = (pages.clone(), stack.clone(), views.clone());
        let (ctx, narrow) = (ctx.clone(), narrow.clone());
        Rc::new(move || {
            let shown = stack.visible_child_name();
            let old_tabs: Vec<Option<String>> = views
                .borrow()
                .iter()
                .map(|v| v.tabs.as_ref()?.visible_child_name().map(Into::into))
                .collect();
            while let Some(child) = stack.first_child() {
                stack.remove(&child);
            }
            let built: Vec<View> = pages
                .iter()
                .map(|page| match &page.body {
                    Body::Displays => displays::view(&ctx),
                    Body::Tabs(tabs) => layout::tabbed(tabs, &ctx),
                })
                .collect();
            for (i, (page, view)) in pages.iter().zip(&built).enumerate() {
                stack.add_named(&view.widget, Some(page.id));
                if let (Some(tabs), Some(Some(name))) = (&view.tabs, old_tabs.get(i)) {
                    tabs.set_visible_child_name(name);
                }
                for split in &view.splits {
                    layout::set_narrow(split, narrow.get());
                }
            }
            if let Some(name) = shown {
                stack.set_visible_child_name(&name);
            }
            *views.borrow_mut() = built;
        })
    };
    fill();

    // sidebar

    let sidebar_list = gtk::ListBox::new();
    sidebar_list.set_selection_mode(gtk::SelectionMode::Single);
    sidebar_list.add_css_class("navigation-sidebar");
    for page in pages.iter() {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.set_margin_top(4);
        row.set_margin_bottom(4);
        row.set_margin_start(2);
        row.set_margin_end(2);
        let (symbol, badge) = icon(page.id);
        let badge_box = gtk::CenterBox::new();
        badge_box.add_css_class("page-badge");
        badge_box.add_css_class(badge);
        // a fixed square: the badge must not grow to fill the row, so nothing in it may expand
        badge_box.set_halign(gtk::Align::Center);
        badge_box.set_valign(gtk::Align::Center);
        badge_box.set_hexpand(false);
        badge_box.set_vexpand(false);
        badge_box.set_size_request(24, 24);
        let badge_icon = gtk::Image::from_icon_name(symbol);
        badge_icon.set_pixel_size(14);
        badge_icon.set_hexpand(false);
        badge_icon.set_vexpand(false);
        badge_icon.set_halign(gtk::Align::Center);
        badge_icon.set_valign(gtk::Align::Center);
        // a CenterBox puts the icon in the exact middle, a plain Box would pack it to the left
        badge_box.set_center_widget(Some(&badge_icon));
        row.append(&badge_box);
        row.append(
            &gtk::Label::builder()
                .label(tr(page.title))
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build(),
        );
        sidebar_list.append(&row);
    }
    let no_results = adw::StatusPage::builder()
        .icon_name("system-search-symbolic")
        .title(tr("No Results Found"))
        .description(tr("Try a different search"))
        .build();
    no_results.add_css_class("compact");
    sidebar_list.set_placeholder(Some(&no_results));
    {
        let pages = pages.clone();
        sidebar_list.set_header_func(move |row, _| {
            let title = pages.get(row.index() as usize).and_then(|p| heading(p.id));
            let label = title.map(|title| {
                let label = gtk::Label::new(Some(tr(title)));
                label.set_xalign(0.0);
                label.add_css_class("nav-heading");
                label.add_css_class("dim-label");
                label
            });
            row.set_header(label.as_ref());
        });
    }

    let search_text: Rc<Vec<String>> = Rc::new(pages.iter().map(|p| p.search_text()).collect());
    let search_entry = gtk::SearchEntry::new();
    search_entry.set_placeholder_text(Some(tr("Search settings  Ctrl F")));
    search_entry.set_margin_start(10);
    search_entry.set_margin_end(10);
    search_entry.set_margin_bottom(6);
    let matches = {
        let (search_text, search_entry) = (search_text.clone(), search_entry.clone());
        move |index: usize| {
            let query = search_entry.text().to_lowercase();
            query
                .split_whitespace()
                .all(|word| search_text.get(index).is_some_and(|t| t.contains(word)))
        }
    };
    {
        let matches = matches.clone();
        sidebar_list.set_filter_func(move |row| matches(row.index() as usize));
    }

    let split = adw::NavigationSplitView::new();

    search_entry.set_key_capture_widget(Some(&window));
    // the tab that holds what was searched for
    let show_tab: Rc<dyn Fn()> = {
        let (pages, views) = (pages.clone(), views.clone());
        let (list, entry) = (sidebar_list.clone(), search_entry.clone());
        Rc::new(move || {
            let query = entry.text().to_lowercase();
            let Some(index) = list.selected_row().map(|r| r.index() as usize) else {
                return;
            };
            let views = views.borrow();
            let (Some(page), Some(view)) = (pages.get(index), views.get(index)) else {
                return;
            };
            let (Body::Tabs(tabs), Some(stack), false) =
                (&page.body, &view.tabs, query.trim().is_empty())
            else {
                return;
            };
            let found = tabs.iter().find(|tab| {
                let text = tab.search_text();
                query.split_whitespace().all(|word| text.contains(word))
            });
            if let Some(tab) = found {
                stack.set_visible_child_name(tab.id);
            }
        })
    };

    {
        // keep a page selected that is actually visible, and let Enter jump to the first hit
        let (list, matches, count) = (sidebar_list.clone(), matches.clone(), pages.len());
        let show_tab = show_tab.clone();
        search_entry.connect_search_changed(move |_| {
            list.invalidate_filter();
            let current = list.selected_row().map(|r| r.index() as usize);
            if current.map_or(true, |i| !matches(i)) {
                if let Some(first) = (0..count).find(|i| matches(*i)) {
                    list.select_row(list.row_at_index(first as i32).as_ref());
                }
            }
            show_tab();
        });
    }
    {
        let (list, split, count) = (sidebar_list.clone(), split.clone(), pages.len());
        search_entry.connect_activate(move |_| {
            if let Some(first) = (0..count).find(|i| matches(*i)) {
                list.select_row(list.row_at_index(first as i32).as_ref());
                split.set_show_content(true);
            }
        });
    }

    let menu = gtk::gio::Menu::new();
    menu.append(Some(tr("Open Config File")), Some("win.open-config"));
    menu.append(
        Some(tr("Split Config Into Files…")),
        Some("win.split-config"),
    );
    menu.append(Some(tr("About jff Settings")), Some("win.about"));
    menu.append(Some(tr("Quit")), Some("app.quit"));
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text(tr("Main Menu"))
        .primary(true)
        .menu_model(&menu)
        .build();

    let sidebar_header = adw::HeaderBar::new();
    sidebar_header.pack_end(&menu_button);
    let sidebar_scroll = gtk::ScrolledWindow::new();
    sidebar_scroll.set_vexpand(true);
    sidebar_scroll.set_child(Some(&sidebar_list));
    let sidebar_view = adw::ToolbarView::new();
    sidebar_view.add_top_bar(&sidebar_header);
    sidebar_view.add_top_bar(&search_entry);
    sidebar_view.set_content(Some(&sidebar_scroll));
    let sidebar_page = adw::NavigationPage::new(&sidebar_view, tr("Settings"));

    // content

    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content_box.append(&banner);
    content_box.append(&stack);
    toasts.set_child(Some(&content_box));
    let content_view = adw::ToolbarView::new();
    let content_header = adw::HeaderBar::new();
    content_header.set_show_title(false);
    let title = gtk::Label::new(None);
    title.add_css_class("page-title");
    title.set_margin_start(18);
    content_header.pack_start(&title);
    content_header.pack_end(&undo);
    content_header.pack_end(&applied);
    content_view.add_top_bar(&content_header);
    content_view.set_content(Some(&toasts));
    let first_title = pages.first().map_or("", |p| tr(p.title));
    let content_page = adw::NavigationPage::new(&content_view, first_title);

    split.set_sidebar(Some(&sidebar_page));
    split.set_content(Some(&content_page));
    split.set_min_sidebar_width(236.0);
    split.set_max_sidebar_width(260.0);

    {
        let entries: Vec<(&'static str, &'static str)> =
            pages.iter().map(|p| (p.id, tr(p.title))).collect();
        let stack = stack.clone();
        let content_page = content_page.clone();
        let show_tab = show_tab.clone();
        sidebar_list.connect_row_selected(move |_, row| {
            let Some(row) = row else { return };
            if let Some((id, name)) = usize::try_from(row.index())
                .ok()
                .and_then(|i| entries.get(i))
            {
                stack.set_visible_child_name(id);
                content_page.set_title(name);
                title.set_label(name);
                show_tab();
            }
        });
    }
    {
        // only a real click should slide to the content when the window is narrow,
        // selecting the first page on startup must not
        let split = split.clone();
        sidebar_list.connect_row_activated(move |_, _| split.set_show_content(true));
    }
    if let Some(first) = sidebar_list.row_at_index(0) {
        sidebar_list.select_row(Some(&first));
    }

    // only one breakpoint applies at a time: first the columns stack, then sidebar and content
    // take turns
    let stack_columns: Rc<dyn Fn(bool)> = {
        let (views, narrow) = (views.clone(), narrow.clone());
        Rc::new(move |on| {
            narrow.set(on);
            for split in views.borrow().iter().flat_map(|v| &v.splits) {
                layout::set_narrow(split, on);
            }
        })
    };
    for (width, collapse) in [(1080.0, false), (760.0, true)] {
        let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            width,
            adw::LengthUnit::Sp,
        ));
        if collapse {
            breakpoint.add_setter(&split, "collapsed", Some(&true.to_value()));
        }
        let apply = stack_columns.clone();
        breakpoint.connect_apply(move |_| apply(true));
        let unapply = stack_columns.clone();
        breakpoint.connect_unapply(move |_| unapply(false));
        window.add_breakpoint(breakpoint);
    }

    // undo

    let undo_action = gtk::gio::SimpleAction::new("undo", None);
    {
        let (cfg, pending, save_now) = (cfg.clone(), pending.clone(), save_now.clone());
        let (toast, fill, applied) = (ctx.toast.clone(), fill.clone(), applied.clone());
        let undo = undo.clone();
        undo_action.connect_activate(move |_, _| {
            // an edit still waiting for its save is the one to take back
            if let Some(id) = pending.borrow_mut().take() {
                id.remove();
                save_now();
            }
            if !cfg.borrow().can_undo() {
                return;
            }
            let result = cfg.borrow_mut().undo();
            match result {
                Ok(()) => {
                    fill();
                    toast(tr("Change undone").to_owned());
                }
                Err(e) => toast(trf!("Couldn't undo: {error}", error = e)),
            }
            undo.set_sensitive(cfg.borrow().can_undo());
            applied.set_visible(cfg.borrow().can_undo());
        });
    }
    window.add_action(&undo_action);
    app.set_accels_for_action("win.undo", &["<Control>z"]);
    {
        let action = undo_action.clone();
        undo.connect_clicked(move |_| action.activate(None));
    }

    // actions

    let quit_action = gtk::gio::SimpleAction::new("quit", None);
    {
        let window = window.downgrade();
        quit_action.connect_activate(move |_, _| {
            if let Some(window) = window.upgrade() {
                window.close();
            }
        });
    }
    app.add_action(&quit_action);
    app.set_accels_for_action("app.quit", &["<Control>q"]);

    let search_action = gtk::gio::SimpleAction::new("search", None);
    {
        let (entry, split) = (search_entry.clone(), split.clone());
        search_action.connect_activate(move |_, _| {
            split.set_show_content(false);
            entry.grab_focus();
        });
    }
    window.add_action(&search_action);
    app.set_accels_for_action("win.search", &["<Control>f"]);

    let about_action = gtk::gio::SimpleAction::new("about", None);
    {
        let window = window.downgrade();
        about_action.connect_activate(move |_, _| {
            let Some(window) = window.upgrade() else {
                return;
            };
            adw::AboutWindow::builder()
                .transient_for(&window)
                .application_name(tr(TITLE))
                .application_icon("preferences-system-symbolic")
                .developer_name(tr("The jff developers"))
                .version(env!("CARGO_PKG_VERSION"))
                .comments(tr("Edit the settings of the jff compositor"))
                .license_type(gtk::License::Gpl30)
                .build()
                .present();
        });
    }
    window.add_action(&about_action);

    let open_action = gtk::gio::SimpleAction::new("open-config", None);
    {
        let window = window.downgrade();
        let toast = ctx.toast.clone();
        open_action.connect_activate(move |_, _| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let file = gtk::gio::File::for_path(&config_path);
            let toast = toast.clone();
            gtk::FileLauncher::new(Some(&file)).launch(
                Some(&window),
                gtk::gio::Cancellable::NONE,
                move |result| {
                    if let Err(e) = result {
                        if !e.matches(gtk::DialogError::Dismissed) {
                            toast(trf!("Couldn't open the config file: {error}", error = e));
                        }
                    }
                },
            );
        });
    }
    window.add_action(&open_action);

    let split_action = gtk::gio::SimpleAction::new("split-config", None);
    {
        let window = window.downgrade();
        let (cfg, toast, banner) = (cfg.clone(), ctx.toast.clone(), banner.clone());
        split_action.connect_activate(move |_, _| {
            if let Some(window) = window.upgrade() {
                offer_split(&window, cfg.clone(), toast.clone(), banner.clone());
            }
        });
    }
    window.add_action(&split_action);

    window.set_content(Some(&split));
    // don't lose an edit that is still waiting for its save
    window.connect_close_request(move |_| {
        if let Some(id) = pending.borrow_mut().take() {
            id.remove();
            save_now();
        }
        gtk::glib::Propagation::Proceed
    });
    window.present();

    // a config that is one file gets offered the split once, after the window is up
    if cfg.borrow().can_split() && !cfg.borrow().split_declined() {
        let (window, cfg, toast, banner) = (
            window.clone(),
            cfg.clone(),
            ctx.toast.clone(),
            banner.clone(),
        );
        gtk::glib::idle_add_local_once(move || offer_split(&window, cfg, toast, banner));
    }
}
