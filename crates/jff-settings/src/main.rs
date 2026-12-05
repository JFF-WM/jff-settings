mod displays;
mod extras;
mod keyboard;
mod lists;
mod pages;
mod rules;
mod widgets;

use adw::prelude::*;
use gtk4 as gtk;
use jff_settings_core::JffConfig;
use libadwaita as adw;
use pages::Body;
use std::cell::RefCell;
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

fn icon(page_id: &str) -> &'static str {
    match page_id {
        "appearance" => "preferences-desktop-appearance-symbolic",
        "effects" => "applications-graphics-symbolic",
        "multitasking" => "view-grid-symbolic",
        "containers" => "view-dual-symbolic",
        "displays" => "video-display-symbolic",
        "keyboard" => "input-keyboard-symbolic",
        "pointer" => "input-mouse-symbolic",
        "shortcuts" => "preferences-desktop-keyboard-shortcuts-symbolic",
        "rules" => "window-new-symbolic",
        "startup" => "system-run-symbolic",
        _ => "preferences-system-symbolic",
    }
}

/// The color of the badge behind a page's icon in the sidebar.
fn badge(page_id: &str) -> &'static str {
    match page_id {
        "displays" => "badge-blue",
        "appearance" => "badge-purple",
        "effects" => "badge-pink",
        "multitasking" => "badge-teal",
        "containers" => "badge-indigo",
        "keyboard" => "badge-slate",
        "pointer" => "badge-green",
        "shortcuts" => "badge-orange",
        "rules" => "badge-yellow",
        "startup" => "badge-red",
        _ => "badge-slate",
    }
}

const CSS: &str = "
.page-badge {
    min-width: 30px;
    min-height: 30px;
    border-radius: 9px;
    color: white;
    box-shadow: inset 0 -1px 0 alpha(black, 0.18), 0 1px 2px alpha(black, 0.25);
}
.badge-blue   { background-image: linear-gradient(135deg, #62a0ea, #1c71d8); }
.badge-purple { background-image: linear-gradient(135deg, #c061cb, #813d9c); }
.badge-pink   { background-image: linear-gradient(135deg, #ee6fa6, #c64600); }
.badge-teal   { background-image: linear-gradient(135deg, #5bc8af, #1a8d9e); }
.badge-indigo { background-image: linear-gradient(135deg, #8a7fe0, #4a3a9c); }
.badge-slate  { background-image: linear-gradient(135deg, #9a9996, #5e5c64); }
.badge-green  { background-image: linear-gradient(135deg, #57e389, #26a269); }
.badge-orange { background-image: linear-gradient(135deg, #ffa348, #e66100); }
.badge-yellow { background-image: linear-gradient(135deg, #f8e45c, #d99a06); }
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
";

fn load_css() {
    let provider = gtk::CssProvider::new();
    #[allow(deprecated)]
    provider.load_from_data(CSS);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn main() -> gtk::glib::ExitCode {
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
            "The config is already split into several files, or there is nothing in it yet"
                .to_owned(),
        );
        return;
    }
    let dialog = adw::MessageDialog::new(
        Some(window),
        Some("Split the Configuration Into Several Files?"),
        Some(
            "Every kind of setting gets a file of its own in the cfg folder next to config.kdl: \
             rules.kdl, keybinds.kdl, display.kdl and so on. config.kdl then only says include for \
             each of them. jff behaves the same, and jff-settings writes each new setting to the \
             file made for it.\n\nA copy of your current file is kept as config.kdl.pre-split.bak.",
        ),
    );
    dialog.add_responses(&[
        ("later", "Not Now"),
        ("never", "Keep One File"),
        ("split", "Split Into Files"),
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
                    toast(format!(
                        "Split into {} files in the cfg folder",
                        files.len()
                    ));
                }
                Err(e) => show_error(&banner, &format!("Couldn't split the config: {e}")),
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
        .title(TITLE)
        .default_width(980)
        .default_height(640)
        .build();

    let cfg = match JffConfig::load() {
        Ok(cfg) => cfg,
        Err(e) => {
            // better to stop here than edit a file we couldn't read
            let status = adw::StatusPage::builder()
                .icon_name("dialog-warning-symbolic")
                .title("Can't Read the jff Config")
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
    banner.set_button_label(Some("Dismiss"));
    banner.connect_button_clicked(|b| b.set_revealed(false));
    if cfg.is_new() {
        banner.set_title(&format!(
            "No config yet. The first change creates {}",
            cfg.path().display()
        ));
        banner.set_revealed(true);
    }
    let config_path = cfg.path().to_path_buf();
    let cfg = Rc::new(RefCell::new(cfg));
    let toasts = adw::ToastOverlay::new();

    // a quiet "Applied" in the header after every good save
    let applied = gtk::Revealer::new();
    applied.set_transition_type(gtk::RevealerTransitionType::Crossfade);
    {
        let label = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        label.add_css_class("applied");
        label.append(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
        label.append(&gtk::Label::new(Some("Applied")));
        applied.set_child(Some(&label));
    }
    let applied_count = Rc::new(std::cell::Cell::new(0u32));

    // saves go out half a second after the last edit, so typing in a field doesn't write
    // the file on every keystroke. jff watches it, a good save applies right away
    let pending: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));
    let save_now: Rc<dyn Fn()> = {
        let cfg = cfg.clone();
        let banner = banner.clone();
        let (applied, applied_count) = (applied.clone(), applied_count.clone());
        Rc::new(move || {
            let result = cfg.borrow_mut().save();
            match result {
                Ok(()) => {
                    banner.set_revealed(false);
                    let generation = applied_count.get().wrapping_add(1);
                    applied_count.set(generation);
                    applied.set_reveal_child(true);
                    let (applied, applied_count) = (applied.clone(), applied_count.clone());
                    gtk::glib::timeout_add_local_once(
                        std::time::Duration::from_millis(2_000),
                        move || {
                            // a newer save keeps it up a little longer
                            if applied_count.get() == generation {
                                applied.set_reveal_child(false);
                            }
                        },
                    );
                }
                Err(e) => {
                    // a banner stays until the next good save: a toast is gone before it is read
                    show_error(
                        &banner,
                        &format!("Not applied, jff refused the config: {e}"),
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

    let pages = pages::build();
    let stack = gtk::Stack::new();
    stack.set_vexpand(true);
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(150);
    for page in &pages {
        let widget: gtk::Widget = match &page.body {
            Body::Groups(groups) => {
                let prefs = adw::PreferencesPage::new();
                widgets::build_groups(&prefs, groups, &[], &ctx);
                prefs.upcast()
            }
            Body::Outputs(extra) => displays::page(extra, &ctx),
            Body::Rules => rules::rules_page(&ctx),
            Body::Binds => lists::binds_page(&ctx),
            Body::Pointer => lists::pointer_page(&ctx),
            Body::Containers => lists::containers_page(&ctx),
            Body::Keyboard(groups) => keyboard::page(groups, &ctx),
        };
        stack.add_named(&widget, Some(page.id));
    }

    // sidebar

    let sidebar_list = gtk::ListBox::new();
    sidebar_list.set_selection_mode(gtk::SelectionMode::Single);
    sidebar_list.add_css_class("navigation-sidebar");
    for page in &pages {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.set_margin_top(6);
        row.set_margin_bottom(6);
        row.set_margin_start(6);
        row.set_margin_end(6);
        let badge_box = gtk::CenterBox::new();
        badge_box.add_css_class("page-badge");
        badge_box.add_css_class(badge(page.id));
        // a fixed square: the badge must not grow to fill the row, so nothing in it may expand
        badge_box.set_halign(gtk::Align::Center);
        badge_box.set_valign(gtk::Align::Center);
        badge_box.set_hexpand(false);
        badge_box.set_vexpand(false);
        badge_box.set_size_request(30, 30);
        let badge_icon = gtk::Image::from_icon_name(icon(page.id));
        badge_icon.set_pixel_size(16);
        badge_icon.set_hexpand(false);
        badge_icon.set_vexpand(false);
        badge_icon.set_halign(gtk::Align::Center);
        badge_icon.set_valign(gtk::Align::Center);
        // a CenterBox puts the icon in the exact middle, a plain Box would pack it to the left
        badge_box.set_center_widget(Some(&badge_icon));
        row.append(&badge_box);
        row.append(
            &gtk::Label::builder()
                .label(page.title)
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build(),
        );
        sidebar_list.append(&row);
    }
    let no_results = adw::StatusPage::builder()
        .icon_name("system-search-symbolic")
        .title("No Results Found")
        .description("Try a different search")
        .build();
    no_results.add_css_class("compact");
    sidebar_list.set_placeholder(Some(&no_results));

    let search_text: Rc<Vec<String>> = Rc::new(pages.iter().map(|p| p.search_text()).collect());
    let search_entry = gtk::SearchEntry::new();
    search_entry.set_placeholder_text(Some("Search Settings"));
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

    let search_bar = gtk::SearchBar::new();
    search_bar.set_child(Some(&search_entry));
    search_bar.connect_entry(&search_entry);
    search_bar.set_key_capture_widget(Some(&window));

    let search_toggle = gtk::ToggleButton::new();
    search_toggle.set_icon_name("system-search-symbolic");
    search_toggle.set_tooltip_text(Some("Search (Ctrl+F)"));
    search_bar
        .bind_property("search-mode-enabled", &search_toggle, "active")
        .bidirectional()
        .sync_create()
        .build();

    {
        // keep a page selected that is actually visible, and let Enter jump to the first hit
        let (list, matches, count) = (sidebar_list.clone(), matches.clone(), pages.len());
        search_entry.connect_search_changed(move |_| {
            list.invalidate_filter();
            let current = list.selected_row().map(|r| r.index() as usize);
            if current.map_or(true, |i| !matches(i)) {
                if let Some(first) = (0..count).find(|i| matches(*i)) {
                    list.select_row(list.row_at_index(first as i32).as_ref());
                }
            }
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
    menu.append(Some("Open Config File"), Some("win.open-config"));
    menu.append(Some("Split Config Into Files…"), Some("win.split-config"));
    menu.append(Some("About jff Settings"), Some("win.about"));
    menu.append(Some("Quit"), Some("app.quit"));
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main Menu")
        .primary(true)
        .menu_model(&menu)
        .build();

    let sidebar_header = adw::HeaderBar::new();
    sidebar_header.pack_start(&search_toggle);
    sidebar_header.pack_end(&menu_button);
    let sidebar_scroll = gtk::ScrolledWindow::new();
    sidebar_scroll.set_vexpand(true);
    sidebar_scroll.set_child(Some(&sidebar_list));
    let sidebar_view = adw::ToolbarView::new();
    sidebar_view.add_top_bar(&sidebar_header);
    sidebar_view.add_top_bar(&search_bar);
    sidebar_view.set_content(Some(&sidebar_scroll));
    let sidebar_page = adw::NavigationPage::new(&sidebar_view, "Settings");

    // content

    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content_box.append(&banner);
    content_box.append(&stack);
    toasts.set_child(Some(&content_box));
    let content_view = adw::ToolbarView::new();
    let content_header = adw::HeaderBar::new();
    content_header.pack_end(&applied);
    content_view.add_top_bar(&content_header);
    content_view.set_content(Some(&toasts));
    let first_title = pages.first().map_or("", |p| p.title);
    let content_page = adw::NavigationPage::new(&content_view, first_title);

    split.set_sidebar(Some(&sidebar_page));
    split.set_content(Some(&content_page));
    split.set_min_sidebar_width(240.0);
    split.set_max_sidebar_width(300.0);

    {
        let entries: Vec<(&'static str, &'static str)> =
            pages.iter().map(|p| (p.id, p.title)).collect();
        let stack = stack.clone();
        let content_page = content_page.clone();
        sidebar_list.connect_row_selected(move |_, row| {
            let Some(row) = row else { return };
            if let Some((id, title)) = usize::try_from(row.index())
                .ok()
                .and_then(|i| entries.get(i))
            {
                stack.set_visible_child_name(id);
                content_page.set_title(title);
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

    // narrow windows: sidebar and content take turns, like the real Settings
    let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        560.0,
        adw::LengthUnit::Sp,
    ));
    breakpoint.add_setter(&split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(breakpoint);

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
        let toggle = search_toggle.clone();
        search_action.connect_activate(move |_, _| toggle.set_active(!toggle.is_active()));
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
                .application_name(TITLE)
                .application_icon("preferences-system-symbolic")
                .developer_name("The jff developers")
                .version(env!("CARGO_PKG_VERSION"))
                .comments("Edit the settings of the jff compositor")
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
                            toast(format!("Couldn't open the config file: {e}"));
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
