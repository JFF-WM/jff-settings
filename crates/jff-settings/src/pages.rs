//! Everything the window shows, as plain data. widgets.rs and lists.rs turn it into rows.
//!
//! Paths, ranges and defaults were checked against src/config/mod.rs in the compositor.
//! New setting: add a Field here. New page: add a Page in build() and an icon in main.rs.
//!
//! Capitalization follows the GNOME HIG: Title Case for pages, groups and row titles,
//! sentence case (no final period) for subtitles.

use jff_settings_core::i18n::tr;

pub enum Kind {
    /// Whole number in min..=max. `default` is used when the key is missing, `block_default`
    /// when the parent block exists but the key doesn't (`border { }` alone is a 2px border,
    /// no border block at all is none). `optional` adds a reset button, `positional` is for
    /// `parent N` written as `parent { child N }`.
    Int {
        min: i64,
        max: i64,
        default: i64,
        block_default: Option<i64>,
        optional: bool,
        positional: bool,
    },
    /// Decimal number. `digits` is how many decimals the row shows, `optional` adds a reset
    /// button that removes the key.
    Float {
        min: f64,
        max: f64,
        step: f64,
        digits: u32,
        default: f64,
        optional: bool,
    },
    /// Bare name is on, `#false` is off.
    Flag { default: bool },
    /// Switch for things that only exist by being written (`off`, `content-type-hint`).
    Presence,
    /// Unset, yes or no. `unset` is what the first entry says ("Any", "Default").
    Tri { unset: &'static str },
    /// `path` is a block that gets turned off by an `off` line inside it. `needs_block` is for
    /// blocks that only exist when they're on (blur).
    Enable { needs_block: bool },
    /// Pairs of (value in the file, label in the list).
    Choice {
        options: &'static [(&'static str, &'static str)],
        default: &'static str,
    },
    /// Like `Choice`, but the first entry (`unset`) removes the key, so the device or the
    /// compositor keeps its own default.
    Pick {
        options: &'static [(&'static str, &'static str)],
        unset: &'static str,
    },
    /// Free text, empty removes the key. Applied with Enter or the check button.
    Text,
    /// `mode "WIDTHxHEIGHT@HZ"` of a display: a searchable list of what the display offers
    /// (from `wlr-randr`) with Automatic first, or a text entry when there is no list.
    Mode,
    /// `scale` of a display: Default, then the usual percentages. A value written by hand
    /// that isn't one of them gets its own entry, so it is never lost.
    Scale,
    /// Written as "#rrggbbaa".
    Color {
        default: &'static str,
        optional: bool,
    },
    /// A colour, or the word "wallpaper": jff takes it from the wallpaper then.
    WallpaperColor { default: &'static str },
    /// Two numbers on one line, like `position X Y` or `open-size W H`. Can be reset.
    Pair {
        min: i64,
        max: i64,
        default: (i64, i64),
    },
    /// Several short words on one line, like `keys "." ","`. Empty removes the key.
    Words,
    /// Three decimal numbers on one line, like `hdr-white-balance R G B`. Can be reset.
    Triple {
        min: f64,
        max: f64,
        step: f64,
        default: [f64; 3],
    },
}

pub struct Field {
    /// Relative to the root the page builds under (empty for the plain pages).
    pub path: &'static [&'static str],
    /// If set, the value is this property of the node at `path`.
    pub prop: Option<&'static str>,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub kind: Kind,
}

/// A setting that's a list of lines, like `ignore-window "firefox"` or `autostart "foot"`.
#[derive(Clone)]
pub struct TextList {
    pub parent: &'static [&'static str],
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// Title of each entry row.
    pub item: &'static str,
    /// Title of the row that adds an entry.
    pub add: &'static str,
    /// One line is several words (a program plus arguments) instead of a single string.
    pub words: bool,
    /// With `words`, a word that is a whole number is written as a number, not a string.
    pub numbers: bool,
    /// Each line is a panel namespace, picked from the panels jff reports instead of typed.
    pub layers: bool,
}

pub struct Group {
    pub title: &'static str,
    pub description: &'static str,
    pub fields: Vec<Field>,
    pub lists: Vec<TextList>,
    /// First field decides if the others can be edited (blur on or off, border width 0).
    pub gated: bool,
}

/// One block of a column. Most are plain rows, the rest are lists with code of their own.
pub enum Section {
    Rows(Vec<Group>),
    /// Rows of a block that isn't at the top level, like `input { touchpad }`.
    At(&'static [&'static str], Vec<Group>),
    Layouts,
    TapHold,
    Devices,
    Touchscreen,
    Templates,
    ContainerRules,
    LayoutRules,
    Rules,
    HiddenLayers,
    Binds,
}

pub struct Tab {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    /// Extra words the search matches, on top of the titles.
    pub keywords: &'static str,
    pub columns: Vec<Vec<Section>>,
}

pub enum Body {
    /// The monitor map with tabs of its own, see displays.rs.
    Displays,
    Tabs(Vec<Tab>),
}

pub struct Page {
    pub id: &'static str,
    pub title: &'static str,
    pub keywords: &'static str,
    pub body: Body,
}

/// The words as the user sees them, and in English, the way most guides have them.
fn words_of(texts: &[&'static str]) -> String {
    let mut out = String::new();
    for text in texts {
        out.push_str(text);
        out.push(' ');
        if tr(text) != *text {
            out.push_str(tr(text));
            out.push(' ');
        }
    }
    out
}

fn group_text(text: &mut String, g: &Group) {
    for word in [g.title]
        .into_iter()
        .chain(g.fields.iter().map(|f| f.title))
        .chain(g.lists.iter().map(|l| l.title))
    {
        text.push(' ');
        text.push_str(&words_of(&[word]));
    }
}

impl Tab {
    /// Lowercase text the search looks through.
    pub fn search_text(&self) -> String {
        let mut text = words_of(&[self.title, self.keywords]);
        for section in self.columns.iter().flatten() {
            if let Section::Rows(groups) | Section::At(_, groups) = section {
                groups.iter().for_each(|g| group_text(&mut text, g));
            }
        }
        text.to_lowercase()
    }
}

impl Page {
    pub fn search_text(&self) -> String {
        let mut text = words_of(&[self.title, self.keywords]).to_lowercase();
        match &self.body {
            Body::Tabs(tabs) => {
                for tab in tabs {
                    text.push(' ');
                    text.push_str(&tab.search_text());
                }
            }
            Body::Displays => {
                let mut rows = String::new();
                for g in output_groups()
                    .iter()
                    .chain(&color_groups())
                    .chain(&gaming_groups())
                {
                    group_text(&mut rows, g);
                }
                text.push_str(&rows.to_lowercase());
            }
        }
        text
    }
}

/// The groups with these titles, in the order asked.
pub fn only(groups: Vec<Group>, titles: &[&str]) -> Vec<Group> {
    let mut groups: Vec<Option<Group>> = groups.into_iter().map(Some).collect();
    titles
        .iter()
        .filter_map(|title| {
            groups
                .iter_mut()
                .find(|g| g.as_ref().is_some_and(|g| g.title == *title))
                .and_then(Option::take)
        })
        .collect()
}

fn tab(
    id: &'static str,
    title: &'static str,
    icon: &'static str,
    keywords: &'static str,
    columns: Vec<Vec<Section>>,
) -> Tab {
    Tab {
        id,
        title,
        icon,
        keywords,
        columns,
    }
}

fn page(id: &'static str, title: &'static str, keywords: &'static str, tabs: Vec<Tab>) -> Page {
    Page {
        id,
        title,
        keywords,
        body: Body::Tabs(tabs),
    }
}

pub fn build() -> Vec<Page> {
    use Section::*;
    vec![
        Page {
            id: "displays",
            title: "Displays",
            keywords: "monitor output resolution mode refresh rate hdr tone map bt2390 knee content metadata sdr white peak icc profile position vrr tearing color management transfer gamma contrast saturation white balance black level shadow gamut luminance game wine",
            body: Body::Displays,
        },
        page(
            "input",
            "Keyboard and Pointer",
            "input",
            vec![
                tab(
                    "typing",
                    "Typing",
                    "input-keyboard-symbolic",
                    "layout layouts language variant xkb options caps lock escape compose switch alt shift model repeat delay num lock hotkeys",
                    vec![
                        vec![Layouts],
                        vec![Rows(only(keyboard(), &["Typing", "Application Hotkeys", "Advanced"]))],
                    ],
                ),
                tab(
                    "helpers",
                    "Text Helpers",
                    "accessories-character-map-symbolic",
                    "accents accented letters emoji picker spell spelling grammar suggestions languagetool hunspell dictionary tap hold layer qmk home row",
                    vec![
                        vec![Rows(only(keyboard(), &["Accents", "Emoji Picker"])), TapHold],
                        vec![Rows(only(keyboard(), &["Spell Suggestions"]))],
                    ],
                ),
                tab(
                    "pointer",
                    "Mouse and Touch",
                    "input-mouse-symbolic",
                    "cursor theme size hide typing pointer tap click scroll natural acceleration speed profile flat adaptive left handed middle emulation device libinput external touchscreen touch map output",
                    vec![
                        vec![At(&["input", "touchpad"], touchpad_groups()), Touchscreen],
                        vec![
                            At(&["input", "mouse"], mouse_groups()),
                            Rows(cursor_groups()),
                            Devices,
                        ],
                    ],
                ),
            ],
        ),
        page(
            "appearance",
            "Appearance",
            "look style",
            vec![
                tab(
                    "theme",
                    "Theme",
                    "preferences-desktop-appearance-symbolic",
                    "theme dark light mode accent color palette",
                    vec![
                        vec![Rows(only(theme(), &["Theme", "Light Colors"]))],
                        vec![Rows(only(theme(), &["Dark Colors"]))],
                    ],
                ),
                tab(
                    "windows",
                    "Windows",
                    "focus-windows-symbolic",
                    "gaps corners radius border color decorations title bar maximize fill wallpaper accent glow",
                    vec![
                        vec![Rows(only(appearance(), &["Windows"]))],
                        vec![Rows(only(appearance(), &["Border"]))],
                    ],
                ),
                tab(
                    "effects",
                    "Effects",
                    "applications-graphics-symbolic",
                    "blur wallpaper animation fade zoom slide layer radius panel corners osd font bell sound beep",
                    vec![
                        vec![Rows(only(effects(), &["Blur"]))],
                        vec![
                            Rows(only(effects(), &["Window Animations"])),
                            Rows(only(appearance(), &["On-Screen Display", "Bell"])),
                        ],
                    ],
                ),
            ],
        ),
        page(
            "windows",
            "Windows",
            "",
            vec![
                tab(
                    "behavior",
                    "Behavior",
                    "emblem-system-symbolic",
                    "workspaces focus follows mouse warp edge drag maximize freeze sigstop close kill unresponsive",
                    vec![
                        vec![
                            Rows(only(multitasking(), &["Workspaces"])),
                            Rows(only(multitasking(), &["Opening and Dragging", "Unresponsive Windows"])),
                        ],
                        vec![Rows(only(multitasking(), &["Focus", "Freezing Apps"]))],
                    ],
                ),
                tab(
                    "tiling",
                    "Tiling and Tabs",
                    "view-dual-symbolic",
                    "tiling containers groups tile layout name match app id title tag remember hide behind template spawn run apps group tabs tabbed tab strip urgent bottom snap position",
                    vec![
                        vec![Rows(container_groups())],
                        vec![ContainerRules, LayoutRules, Templates],
                    ],
                ),
                tab(
                    "rules",
                    "App Rules",
                    "window-new-symbolic",
                    "window rules match app id title tag dialog floating size workspace open display monitor position centered opacity sticky always on top content type game video container titlebar csd blur program process keep alive running restart crash steam x11 hide private screen sharing share calls capture recordings screenshots layer panel launcher notifications",
                    vec![vec![Rules], vec![HiddenLayers]],
                ),
            ],
        ),
        page(
            "navigation",
            "Navigation",
            "",
            vec![
                tab(
                    "overview",
                    "Overview",
                    "view-grid-symbolic",
                    "overview workspace wall hot corner search",
                    vec![
                        vec![Rows(only(multitasking(), &["Overview", "Overview Containers"]))],
                        vec![Rows(only(multitasking(), &["Workspace Wall", "Hot Corner"]))],
                    ],
                ),
                tab(
                    "zoom",
                    "Switcher and Zoom",
                    "edit-find-symbolic",
                    "switcher alt tab zoom magnifier band glass",
                    vec![
                        vec![Rows(only(multitasking(), &["Window Switcher"]))],
                        vec![Rows(only(multitasking(), &["Zoom"]))],
                    ],
                ),
            ],
        ),
        page(
            "shortcuts",
            "Shortcuts",
            "keyboard shortcuts",
            vec![tab(
                "bindings",
                "Key Bindings",
                "preferences-desktop-keyboard-shortcuts-symbolic",
                "key bindings binds hotkey action spawn show desktop",
                vec![vec![Binds]],
            )],
        ),
        page(
            "system",
            "System",
            "",
            vec![
                tab(
                    "startup",
                    "Startup",
                    "system-run-symbolic",
                    "autostart programs commands shell login restore session apps",
                    vec![vec![Rows(startup())]],
                ),
                tab(
                    "capture",
                    "Capture and Clipboard",
                    "edit-paste-symbolic",
                    "screenshots clipboard history preview folder pointer",
                    vec![
                        vec![Rows(only(system(), &["Screenshots"]))],
                        vec![Rows(only(system(), &["Clipboard"]))],
                    ],
                ),
                tab(
                    "power",
                    "Power and Logs",
                    "system-shutdown-symbolic",
                    "log file level power button suspend gpu render device dpms hang freeze crash restart deadlock",
                    vec![
                        vec![Rows(only(system(), &["Power", "Recovery", "Graphics Card"]))],
                        vec![Rows(only(system(), &["Logging"]))],
                    ],
                ),
            ],
        ),
    ]
}

// ---------------------------------------------------------------- builders

fn field(
    path: &'static [&'static str],
    title: &'static str,
    subtitle: &'static str,
    kind: Kind,
) -> Field {
    Field {
        path,
        prop: None,
        title,
        subtitle,
        kind,
    }
}

fn int(
    path: &'static [&'static str],
    title: &'static str,
    subtitle: &'static str,
    min: i64,
    max: i64,
    default: i64,
) -> Field {
    field(
        path,
        title,
        subtitle,
        Kind::Int {
            min,
            max,
            default,
            block_default: None,
            optional: false,
            positional: false,
        },
    )
}

fn float(
    path: &'static [&'static str],
    title: &'static str,
    subtitle: &'static str,
    (min, max, step, digits): (f64, f64, f64, u32),
    default: f64,
) -> Field {
    field(
        path,
        title,
        subtitle,
        Kind::Float {
            min,
            max,
            step,
            digits,
            default,
            optional: false,
        },
    )
}

fn pick(
    path: &'static [&'static str],
    title: &'static str,
    subtitle: &'static str,
    options: &'static [(&'static str, &'static str)],
    unset: &'static str,
) -> Field {
    field(path, title, subtitle, Kind::Pick { options, unset })
}

/// On, off, or left to the device.
fn tri(path: &'static [&'static str], title: &'static str, subtitle: &'static str) -> Field {
    field(
        path,
        title,
        subtitle,
        Kind::Tri {
            unset: "Device Default",
        },
    )
}

fn flag(
    path: &'static [&'static str],
    title: &'static str,
    subtitle: &'static str,
    default: bool,
) -> Field {
    field(path, title, subtitle, Kind::Flag { default })
}

fn words(path: &'static [&'static str], title: &'static str, subtitle: &'static str) -> Field {
    field(path, title, subtitle, Kind::Words)
}

fn text(path: &'static [&'static str], title: &'static str) -> Field {
    field(path, title, "", Kind::Text)
}

fn color(path: &'static [&'static str], title: &'static str, default: &'static str) -> Field {
    field(
        path,
        title,
        "",
        Kind::Color {
            default,
            optional: false,
        },
    )
}

fn enable(path: &'static [&'static str], title: &'static str, needs_block: bool) -> Field {
    field(path, title, "", Kind::Enable { needs_block })
}

fn choice(
    path: &'static [&'static str],
    title: &'static str,
    subtitle: &'static str,
    options: &'static [(&'static str, &'static str)],
    default: &'static str,
) -> Field {
    field(path, title, subtitle, Kind::Choice { options, default })
}

impl Field {
    fn hint(mut self, subtitle: &'static str) -> Self {
        self.subtitle = subtitle;
        self
    }

    fn block_default(mut self, value: i64) -> Self {
        if let Kind::Int { block_default, .. } = &mut self.kind {
            *block_default = Some(value);
        }
        self
    }

    fn optional(mut self) -> Self {
        match &mut self.kind {
            Kind::Int { optional, .. }
            | Kind::Float { optional, .. }
            | Kind::Color { optional, .. } => *optional = true,
            _ => {}
        }
        self
    }

    fn positional(mut self) -> Self {
        if let Kind::Int { positional, .. } = &mut self.kind {
            *positional = true;
        }
        self
    }

    fn prop(mut self, prop: &'static str) -> Self {
        self.prop = Some(prop);
        self
    }
}

fn group(title: &'static str, fields: Vec<Field>) -> Group {
    Group {
        title,
        description: "",
        fields,
        lists: Vec::new(),
        gated: false,
    }
}

impl Group {
    fn gated(mut self) -> Self {
        self.gated = true;
        self
    }

    fn described(mut self, description: &'static str) -> Self {
        self.description = description;
        self
    }

    fn lists(mut self, lists: Vec<TextList>) -> Self {
        self.lists = lists;
        self
    }
}

fn list(
    parent: &'static [&'static str],
    name: &'static str,
    title: &'static str,
    item: &'static str,
    add: &'static str,
) -> TextList {
    TextList {
        parent,
        name,
        title,
        description: "",
        item,
        add,
        words: false,
        numbers: false,
        layers: false,
    }
}

// ------------------------------------------------------------------- pages

fn appearance() -> Vec<Group> {
    const ANIMATE: &[(&str, &str)] = &[
        ("none", "None"),
        ("spin", "Spin"),
        ("sweep", "Sweep"),
        ("smoke", "Smoke"),
        ("neon", "Neon"),
        ("aurora", "Aurora"),
    ];
    const LOOK: &[(&str, &str)] = &[("plain", "Plain"), ("paper", "Paper"), ("glow", "Glow")];
    vec![
        group(
            "Windows",
            vec![
                int(
                    &["gaps"],
                    "Gaps",
                    "Space around maximized windows, in pixels",
                    0,
                    512,
                    0,
                ),
                int(
                    &["radius"],
                    "Corner Radius",
                    "In pixels, 0 for square corners",
                    0,
                    256,
                    0,
                ),
                int(
                    &["popup-radius"],
                    "Popup Corner Radius",
                    "Follows the corner radius when not set",
                    0,
                    256,
                    0,
                )
                .optional(),
                flag(
                    &["no-client-decorations"],
                    "Server-Side Decorations Only",
                    "Ask windows not to draw their own title bar",
                    false,
                ),
                flag(
                    &["maximize-fill"],
                    "Maximized Windows Fill the Screen",
                    "No gap, border or rounded corners around a maximized window. Off gives them back",
                    true,
                ),
            ],
        ),
        group(
            "Border",
            vec![
                int(
                    &["border", "width"],
                    "Border Width",
                    "In pixels, 0 turns the border off",
                    0,
                    64,
                    0,
                )
                .block_default(2),
                int(
                    &["border", "fade-ms"],
                    "Focus Fade",
                    "How long the color takes to change, in milliseconds",
                    0,
                    5_000,
                    150,
                ),
                choice(
                    &["border", "look"],
                    "Look",
                    "Paper is a sheet around the window. Glow blends the two focused colors and lights up what is around the window",
                    LOOK,
                    "plain",
                ),
                color(&["border", "color"], "Color", "#4a4c5cff"),
                field(
                    &["border", "focus-color"],
                    "Focused Color",
                    "Your own, or the strongest color of the wallpaper",
                    Kind::WallpaperColor {
                        default: "#6b9bf5ff",
                    },
                ),
                field(
                    &["border", "focus-color-2"],
                    "Second Focused Color",
                    "For an animated or glowing border. Not set, it is taken from the wallpaper when the focused color is",
                    Kind::Color {
                        default: "#6b9bf5ff",
                        optional: true,
                    },
                ),
                choice(
                    &["border", "animate"],
                    "Animation",
                    "Only with the plain look",
                    ANIMATE,
                    "none",
                ),
                int(
                    &["border", "period-ms"],
                    "Animation Period",
                    "Time for one turn, in milliseconds",
                    0,
                    600_000,
                    3_000,
                ),
            ],
        )
        .gated(),
        group(
            "Bell",
            vec![
                flag(
                    &["bell", "silent"],
                    "No Sound",
                    "A terminal or an app that rings stays quiet",
                    false,
                ),
                flag(
                    &["bell", "visual"],
                    "Show a Notice",
                    "Says which window rang",
                    false,
                ),
                text(&["bell", "sound"], "Sound File, the Built-In One When Empty"),
            ],
        ),
        group(
            "On-Screen Display",
            vec![
                enable(&["osd"], "On-Screen Display", false),
                int(
                    &["osd", "timeout-ms"],
                    "Timeout",
                    "In milliseconds, from 100 to 60000",
                    100,
                    60_000,
                    1_800,
                ),
                text(&["osd", "font"], "Font Family"),
            ],
        )
        .gated(),
    ]
}

/// The colours of one mode of `theme { }`.
macro_rules! palette {
    ($title:literal, $mode:literal, $($default:literal),+) => {
        group(
            $title,
            [$($default),+]
                .into_iter()
                .zip([
                    (&["theme", $mode, "accent"] as &[&str], "Accent", "The focused window and what is selected"),
                    (&["theme", $mode, "on-accent"], "Text on the Accent", ""),
                    (&["theme", $mode, "base"], "Window Background", ""),
                    (&["theme", $mode, "surface"], "Cards, Lists and Notices", ""),
                    (&["theme", $mode, "raised"], "Buttons", ""),
                    (&["theme", $mode, "border"], "Border", ""),
                    (&["theme", $mode, "text"], "Text", ""),
                    (&["theme", $mode, "text-dim"], "Dimmed Text", ""),
                    (&["theme", $mode, "success"], "Success", ""),
                    (&["theme", $mode, "warning"], "Warning", ""),
                    (&["theme", $mode, "error"], "Error", ""),
                ])
                .map(|(default, (path, title, subtitle))| {
                    color(path, title, default).optional().hint(subtitle)
                })
                .collect(),
        )
    };
}

/// `theme { }`: jff, and the programs that ask it for its colours.
fn theme() -> Vec<Group> {
    vec![
        group(
            "Theme",
            vec![choice(
                &["theme", "mode"],
                "Colors",
                "",
                &[("dark", "Dark"), ("light", "Light")],
                "dark",
            )],
        )
        .described("Used by jff's borders, tabs, notices and overview, and by the programs that belong to it, such as jfconnect. A color set for one of those on its own page wins"),
        palette!(
            "Dark Colors", "dark", "#6b9bf5ff", "#0b1020ff", "#14171fff", "#1c1c23ff", "#2a2b36ff",
            "#4a4c5cff", "#f2f2f7ff", "#a3a3b2ff", "#73d98cff", "#fac24dff", "#f07070ff"
        ),
        palette!(
            "Light Colors", "light", "#2857bdff", "#ffffffff", "#e9eaf0ff", "#fafafcff", "#e1e3ebff",
            "#8a8d9eff", "#1c1c23ff", "#5a5b6bff", "#1a6b35ff", "#855700ff", "#b52828ff"
        ),
    ]
}

fn effects() -> Vec<Group> {
    const OPEN: &[(&str, &str)] = &[
        ("fade", "Fade"),
        ("zoom", "Zoom"),
        ("slide", "Slide"),
        ("pop", "Pop"),
        ("none", "None"),
    ];
    vec![
        group(
            "Blur",
            vec![
                enable(&["blur"], "Blur", true),
                int(
                    &["blur", "passes"],
                    "Passes",
                    "More passes make a softer blur",
                    1,
                    31,
                    3,
                ),
                field(
                    &["blur", "offset"],
                    "Offset",
                    "",
                    Kind::Float {
                        min: 0.1,
                        max: 64.0,
                        step: 0.5,
                        digits: 1,
                        default: 3.0,
                        optional: false,
                    },
                ),
                flag(&["blur", "all-windows"], "Blur All Windows", "", false),
                flag(
                    &["blur", "all-layers"],
                    "Blur All Panels and Overlays",
                    "",
                    false,
                ),
                flag(
                    &["blur", "behind-windows"],
                    "Blur Behind Windows",
                    "",
                    false,
                ),
                flag(
                    &["blur", "layers-wallpaper-only"],
                    "Panels Blur Only the Wallpaper",
                    "Panels and menus ignore the windows behind them",
                    false,
                ),
            ],
        )
        .gated()
        .lists(vec![
            list(
                &["blur"],
                "ignore-layer",
                "Panels Never Blurred",
                "Panel Namespace",
                "Add a Panel Namespace",
            ),
            TextList {
                layers: true,
                ..list(
                    &["blur"],
                    "only-layer",
                    "Only These Panels Are Blurred",
                    "Panel Namespace",
                    "Add a Panel",
                )
            },
            TextList {
                description: "A radius for every panel, like 16, or a namespace and a radius, like JFShell-Bottom 16. The namespace wins",
                words: true,
                numbers: true,
                ..list(
                    &["blur"],
                    "layer-radius",
                    "Corner Radius Behind Panels",
                    "Radius, or Namespace and Radius",
                    "Add a Radius",
                )
            },
            list(
                &["blur"],
                "ignore-window",
                "Apps Never Blurred",
                "App ID",
                "Add an App ID",
            ),
            list(
                &["blur"],
                "only-window",
                "Only These Apps Are Blurred",
                "App ID",
                "Add an App ID",
            ),
        ]),
        group(
            "Window Animations",
            vec![
                enable(&["window-animations"], "Window Animations", false),
                choice(
                    &["window-animations", "open"],
                    "Open Animation",
                    "",
                    OPEN,
                    "fade",
                ),
                int(
                    &["window-animations", "open-ms"],
                    "Open Duration",
                    "In milliseconds",
                    0,
                    10_000,
                    100,
                ),
                int(
                    &["window-animations", "close-ms"],
                    "Close Duration",
                    "In milliseconds",
                    0,
                    10_000,
                    80,
                ),
            ],
        )
        .gated(),
    ]
}

fn multitasking() -> Vec<Group> {
    const OVERVIEW_STYLE: &[(&str, &str)] = &[("plain", "Plain"), ("glass", "Glass")];
    const MODIFIERS: &[(&str, &str)] = &[
        ("Alt", "Alt"),
        ("Super", "Super"),
        ("Ctrl", "Ctrl"),
        ("Shift", "Shift"),
    ];
    vec![
        group(
            "Workspaces",
            vec![
                int(
                    &["workspaces", "count"],
                    "Number of Workspaces",
                    "",
                    1,
                    64,
                    9,
                )
                .positional(),
                flag(
                    &["workspaces", "per-output"],
                    "Workspaces on Each Display",
                    "Every monitor gets its own set",
                    false,
                ),
            ],
        ),
        group(
            "Focus",
            vec![
                flag(
                    &["focus-follows-mouse"],
                    "Focus Follows Mouse",
                    "The keyboard moves to the window under the pointer",
                    false,
                ),
                flag(
                    &["focus-new-windows"],
                    "Focus New Windows",
                    "Off stops a new window from taking the keyboard while you type in another one",
                    true,
                ),
                flag(
                    &["edge-warp"],
                    "Edge Warp",
                    "Pushing the pointer into the edge of a display with no neighbour there sends it to the next display",
                    false,
                ),
                flag(
                    &["pointer-on-transient-outputs"],
                    "Pointer on Virtual Displays",
                    "Lets the mouse and touchpad enter virtual displays (created with jff msg output create or by a client). Off keeps the pointer on the real displays",
                    false,
                ),
                flag(
                    &["warp-mouse-to-focus"],
                    "Mouse Follows Focus",
                    "The pointer jumps to a window that gets focus by other means, like Alt+Tab. Use it with Focus Follows Mouse",
                    false,
                ),
            ],
        ),
        group(
            "Freezing Apps",
            vec![
                flag(
                    &["minimize-on-freeze"],
                    "Minimize Windows When Freezing",
                    "The Freeze Window shortcut minimizes the window first, so a frozen app is out of sight. Unminimizing or maximizing it thaws it",
                    false,
                ),
                flag(
                    &["freeze-sigstop-fallback"],
                    "Stop Apps With a Signal When Freezing Can't",
                    "Apps that share a cgroup with other things, like games started by Steam, can't be frozen cleanly. Off makes the shortcut refuse and say why",
                    true,
                ),
                flag(
                    &["freeze-toast"],
                    "Show a Notice When Freezing",
                    "A toast says what the Freeze Window shortcut froze or thawed. Errors are always shown",
                    true,
                ),
            ],
        ),
        group(
            "Opening and Dragging",
            vec![
                flag(&["maximize-new-windows"], "Maximize New Windows", "", true),
                choice(
                    &["drag-modifier"],
                    "Drag Modifier",
                    "Modifier key for dragging windows",
                    MODIFIERS,
                    "Alt",
                ),
            ],
        ),
        group(
            "Hot Corner",
            vec![
                int(
                    &["hot-corner", "size"],
                    "Size",
                    "In pixels, 0 turns the hot corner off",
                    0,
                    64,
                    0,
                )
                .block_default(4)
                .positional(),
                int(
                    &["hot-corner", "dwell-ms"],
                    "Dwell Time",
                    "How long the pointer waits in the corner, in milliseconds",
                    0,
                    5_000,
                    250,
                ),
                int(
                    &["hot-corner", "touch-size"],
                    "Touch Corner Size",
                    "The corner a finger starts the swipe in, in pixels, 0 for no touch hot corner",
                    0,
                    200,
                    48,
                ),
            ],
        )
        .gated()
        .lists(vec![list(
            &["hot-corner"],
            "monitor",
            "Displays with a Hot Corner",
            "Display",
            "Add a Display Name",
        )]),
        group(
            "Window Switcher",
            vec![
                int(
                    &["switcher", "thumbnail-height"],
                    "Thumbnail Height",
                    "In pixels, jff picks a size when not set",
                    32,
                    4_096,
                    120,
                )
                .optional(),
                int(
                    &["switcher", "slide-ms"],
                    "Slide Duration",
                    "In milliseconds",
                    0,
                    2_000,
                    120,
                ),
                flag(
                    &["switcher", "group-containers"],
                    "Group Containers",
                    "A tiling container is one entry with all its windows in it",
                    true,
                ),
            ],
        ),
        group(
            "Overview",
            vec![
                choice(
                    &["overview", "style"],
                    "Style",
                    "Glass floats every window with a shadow and a title bar. The selected one takes the border's focused color",
                    OVERVIEW_STYLE,
                    "plain",
                ),
                flag(
                    &["overview", "auto-open"],
                    "Open on an Empty Display",
                    "Opens the overview when the display in use has no windows",
                    true,
                ),
                int(
                    &["overview", "animation-ms"],
                    "Animation Duration",
                    "How long it takes to open and close, in milliseconds, 0 for none",
                    0,
                    2_000,
                    320,
                ),
                flag(
                    &["overview", "blur"],
                    "Blur Frames and Search",
                    "Needs blur turned on",
                    false,
                ),
                int(
                    &["overview", "selection-width"],
                    "Selection Outline",
                    "In pixels, 0 for none",
                    0,
                    64,
                    4,
                ),
                color(
                    &["overview", "selection-color"],
                    "Selection Color",
                    "#6b9bf599",
                )
                .hint("Not used by the glass style"),
                int(
                    &["overview", "border"],
                    "Workspace Border",
                    "Border around the workspace squares, in pixels, 0 for none",
                    0,
                    64,
                    2,
                ),
                field(
                    &["overview", "border-color"],
                    "Workspace Border Color",
                    "",
                    Kind::Color {
                        default: "#ebedf980",
                        optional: true,
                    },
                ),
                field(
                    &["overview", "backdrop-color"],
                    "Backdrop Color",
                    "Laid over the whole display behind the workspaces",
                    Kind::Color {
                        default: "#101018ff",
                        optional: true,
                    },
                ),
                field(
                    &["overview", "search-background-color"],
                    "Search Background",
                    "The search box and the grid of apps",
                    Kind::Color {
                        default: "#1c1c23ff",
                        optional: true,
                    },
                ),
                field(
                    &["overview", "search-font-color"],
                    "Search Text Color",
                    "",
                    Kind::Color {
                        default: "#f2f2f7ff",
                        optional: true,
                    },
                ),
            ],
        ),
        group(
            "Overview Containers",
            vec![
                color(
                    &["overview", "container-background-color"],
                    "Background",
                    "#0d0f1a66",
                ),
                int(
                    &["overview", "container-border-width"],
                    "Border Width",
                    "In pixels, 0 for none",
                    0,
                    64,
                    2,
                ),
                color(
                    &["overview", "container-border-color"],
                    "Border Color",
                    "#bfc7e099",
                ),
                color(
                    &["overview", "container-font-color"],
                    "Name Color",
                    "#f2f2f7ff",
                ),
                int(
                    &["overview", "container-radius"],
                    "Corner Radius",
                    "In pixels. Follows the corner radius when not set",
                    0,
                    256,
                    8,
                )
                .optional(),
            ],
        )
        .described("How a tiling container looks in the overview. The glass style shows only the name"),
        group(
            "Workspace Wall",
            vec![
                enable(&["workspace-wall"], "Workspace Wall", true),
                int(
                    &["workspace-wall", "height"],
                    "Height",
                    "In pixels",
                    32,
                    400,
                    96,
                )
                .block_default(96),
                flag(
                    &["workspace-wall", "thumbnails"],
                    "Show Thumbnails",
                    "",
                    true,
                ),
                flag(
                    &["workspace-wall", "follow-window"],
                    "Follow the Dropped Window",
                    "Shows the workspace the window was dropped on and focuses it. Off only sends it",
                    true,
                ),
            ],
        )
        .gated(),
        group(
            "Zoom",
            vec![
                float(
                    &["zoom", "step"],
                    "Zoom Step",
                    "What one zoom-in multiplies the zoom by",
                    (1.01, 4.0, 0.05, 2),
                    1.2,
                ),
                float(
                    &["zoom", "max"],
                    "Maximum Zoom",
                    "The most that zooming in goes to",
                    (1.0, 64.0, 1.0, 1),
                    20.0,
                ),
                choice(
                    &["zoom", "tracking"],
                    "Tracking",
                    "How the part shown follows the pointer",
                    &[
                        ("proportional", "Proportional"),
                        ("centered", "Centered"),
                        ("push", "Push"),
                        ("disabled", "Off"),
                    ],
                    "proportional",
                ),
                choice(
                    &["zoom", "pointer"],
                    "Pointer",
                    "Scale magnifies it with the screen, Keep leaves it at its normal size",
                    &[("scale", "Scale"), ("keep", "Keep Size"), ("hide", "Hide")],
                    "scale",
                ),
                int(
                    &["zoom", "animation-ms"],
                    "Animation Duration",
                    "How long a change of the zoom takes, in milliseconds",
                    0,
                    2_000,
                    200,
                ),
                choice(
                    &["zoom", "scroll-modifier"],
                    "Scroll Modifier",
                    "Hold it and scroll to zoom",
                    &[
                        ("Super", "Super"),
                        ("Alt", "Alt"),
                        ("Ctrl", "Ctrl"),
                        ("Shift", "Shift"),
                        ("none", "Off"),
                    ],
                    "Super",
                ),
                choice(
                    &["zoom", "mode"],
                    "Mode",
                    "Full enlarges the whole screen around the pointer. Band enlarges only a full-width strip that follows the pointer and dims the rest. Switch while running with the Toggle Zoom Mode action",
                    &[("full", "Full Screen"), ("band", "Band")],
                    "full",
                ),
                float(
                    &["zoom", "band-height"],
                    "Band Height",
                    "Band mode: height of the strip, in percent of the display",
                    (5.0, 100.0, 1.0, 0),
                    30.0,
                )
                .optional(),
                float(
                    &["zoom", "band-dim"],
                    "Band Dimming",
                    "Band mode: how dark the rest of the screen is, in percent",
                    (0.0, 100.0, 1.0, 0),
                    40.0,
                )
                .optional(),
                choice(
                    &["zoom", "band-style"],
                    "Band Style",
                    "Flat is a plain strip. Glass is a rounded loupe that bends the picture towards its edges. Flat is used if the GPU rejects the shader",
                    &[("flat", "Flat"), ("glass", "Glass")],
                    "flat",
                ),
                float(
                    &["zoom", "band-radius"],
                    "Glass Corner Radius",
                    "Glass band: corner radius in pixels",
                    (0.0, 1000.0, 1.0, 0),
                    24.0,
                )
                .optional(),
                float(
                    &["zoom", "band-inset"],
                    "Glass Inset",
                    "Glass band: how far the lens is kept in from the left and right edge of the display, in pixels. 0 runs it off the screen",
                    (0.0, 1000.0, 1.0, 0),
                    0.0,
                )
                .optional(),
                float(
                    &["zoom", "band-refraction"],
                    "Glass Refraction",
                    "Glass band: how much the picture bends towards the edges, 0 to 1",
                    (0.0, 1.0, 0.05, 2),
                    0.5,
                )
                .optional(),
                float(
                    &["zoom", "band-chroma"],
                    "Glass Color Fringing",
                    "Glass band: how far red and blue part at the edges, 0 to 1",
                    (0.0, 1.0, 0.05, 2),
                    0.3,
                )
                .optional(),
            ],
        ),
        group(
            "Unresponsive Windows",
            vec![
                flag(
                    &["close-kill", "enable"],
                    "Kill Windows That Don't Close",
                    "Sends SIGKILL to the program of a window still open after it was asked to close. Every other window of that program and anything unsaved is lost",
                    false,
                ),
                float(
                    &["close-kill", "seconds"],
                    "Wait Before Killing",
                    "In seconds",
                    (1.0, 3_600.0, 0.5, 1),
                    5.0,
                ),
            ],
        )
        .gated(),
    ]
}

pub fn color_groups() -> Vec<Group> {
    vec![group(
        "Color for All Displays",
        vec![
            flag(
                &["color-management", "off"],
                "Disable Color Management",
                "Takes effect after a restart",
                false,
            ),
            flag(
                &["color-management", "convert-srgb"],
                "Convert sRGB Windows Too",
                "Stops oversaturation on wide-gamut monitors",
                false,
            ),
            flag(
                &["color-management", "fullscreen-passthrough"],
                "Never Convert Fullscreen Windows",
                "Keeps direct scanout working",
                false,
            ),
            flag(
                &["color-representation", "yuv"],
                "YUV Color Representation",
                "",
                false,
            ),
        ],
    )]
}

pub fn gaming_groups() -> Vec<Group> {
    vec![
        group(
            "Gaming for All Displays",
            vec![
                flag(
                    &["allow-tearing"],
                    "Allow Tearing",
                    "Lower latency in fullscreen games, at the cost of tearing",
                    false,
                ),
                flag(
                    &["force-tearing"],
                    "Force Tearing",
                    "With Allow Tearing, every fullscreen window that covers a display tears, even if it never asked. Games under Wine don't ask",
                    false,
                ),
                flag(
                    &["late-render"],
                    "Draw Just Before the Refresh",
                    "Lowers input lag, by up to about 10 ms at 60 Hz. Not used with VRR or tearing, or on a display of a second graphics card",
                    false,
                ),
                flag(
                    &["wine-single-output"],
                    "Wine Sees One Display",
                    "A Wine program is shown only the display in use when it starts",
                    false,
                ),
            ],
        ),
    ]
}

/// What the keyboard page shows when there is no XKB registry to offer lists from: the names
/// are typed.
pub fn keyboard_text_fallback() -> Vec<Group> {
    vec![group(
        "Layout",
        vec![
            text(&["keyboard", "xkb", "layout"], "Layout"),
            text(&["keyboard", "xkb", "variant"], "Variant"),
            text(&["keyboard", "xkb", "options"], "Options"),
            text(&["keyboard", "xkb", "model"], "Model"),
        ],
    )
    .described("XKB names, like us, de or br for the layout, intl for the variant, caps:escape for options")]
}

/// The groups under the lists of the keyboard page.
fn keyboard() -> Vec<Group> {
    vec![
        group(
            "Typing",
            vec![
                int(
                    &["keyboard", "repeat-delay"],
                    "Repeat Delay",
                    "Time before a held key repeats, in milliseconds",
                    0,
                    10_000,
                    200,
                ),
                int(
                    &["keyboard", "repeat-rate"],
                    "Repeat Rate",
                    "Repeats per second, 0 for no repeat",
                    0,
                    1_000,
                    25,
                ),
                flag(&["keyboard", "numlock"], "Num Lock on at Startup", "", true),
            ],
        ),
        group(
            "Application Hotkeys",
            vec![flag(
                &["global-hotkeys"],
                "Global Hotkeys for Apps",
                "Let apps bind their own hotkeys (xx-hotkey)",
                false,
            )],
        ),
        group(
            "Accents",
            vec![
                enable(&["keyboard", "accent-picker"], "Accents on Press and Hold", true),
                int(
                    &["keyboard", "accent-picker", "hold-ms"],
                    "Hold Time",
                    "Milliseconds a letter is held before its accents show",
                    50,
                    5_000,
                    350,
                ),
            ],
        )
        .described("Hold a letter in a text field to pick an accented one with 1 to 9 or the arrows. While it is on, jff repeats held keys itself. Games get every key straight through")
        .gated()
        .lists(vec![TextList {
            description: "A letter and its accents, at most nine. It replaces the built-in ones for that letter",
            words: true,
            ..list(
                &["keyboard", "accent-picker"],
                "letter",
                "Letters",
                "Letter and Accents",
                "Add a Letter, like e è é ê",
            )
        }]),
        group(
            "Emoji Picker",
            vec![
                enable(&["keyboard", "emoji-picker"], "Emoji Picker", true),
                int(
                    &["keyboard", "emoji-picker", "columns"],
                    "Columns",
                    "",
                    1,
                    32,
                    8,
                ),
                int(
                    &["keyboard", "emoji-picker", "max-results"],
                    "Most Results",
                    "",
                    1,
                    5_000,
                    48,
                ),
                flag(
                    &["keyboard", "emoji-picker", "preedit"],
                    "Show the Search in the Field",
                    "The search text appears underlined in the text field",
                    true,
                ),
                words(
                    &["keyboard", "emoji-picker", "keys"],
                    "Keys That Open It",
                    "One character each, with Super held. The default is . ;",
                ),
            ],
        )
        .described("Super and a key opens a search grid at the text cursor")
        .gated(),
        group(
            "Spell Suggestions",
            vec![
                enable(&["keyboard", "spell-suggest"], "Spell Suggestions", true),
                words(
                    &["keyboard", "spell-suggest", "keys"],
                    "Keys That Ask",
                    "One character each, with Super held. The default is /",
                ),
                int(
                    &["keyboard", "spell-suggest", "max-results"],
                    "Most Suggestions",
                    "From 1 to 9",
                    1,
                    9,
                    5,
                ),
                pick(
                    &["keyboard", "spell-suggest", "backend"],
                    "Where Suggestions Come From",
                    "Automatic picks Command or LanguageTool when one is set, a word list otherwise",
                    &[
                        ("dictionary", "Word List"),
                        ("command", "Command"),
                        ("languagetool", "LanguageTool"),
                    ],
                    "Automatic",
                ),
                text(&["keyboard", "spell-suggest", "dictionary"], "Word List File"),
                text(
                    &["keyboard", "spell-suggest", "command"],
                    "Command, like hunspell -d en_US -a",
                ),
                text(
                    &["keyboard", "spell-suggest", "url"],
                    "LanguageTool Address, like http://127.0.0.1:8081",
                ),
                text(
                    &["keyboard", "spell-suggest", "language"],
                    "Language, like en-US",
                ),
                int(
                    &["keyboard", "spell-suggest", "live-delay-ms"],
                    "Live Suggestion Delay",
                    "Milliseconds of typing pause before a window with Live Spell Suggestions asks",
                    100,
                    10_000,
                    700,
                ),
                choice(
                    &["keyboard", "spell-suggest", "live-modifier"],
                    "Live Suggestion Modifier",
                    "Held with a number, Enter or the arrows to use a live row. Pick one no shortcut uses",
                    &[
                        ("alt", "Alt"),
                        ("ctrl", "Ctrl"),
                        ("shift", "Shift"),
                        ("super", "Super"),
                    ],
                    "alt",
                ),
            ],
        )
        .described("Nothing is read or looked up until the key is pressed. Needs an app that sends the text around its cursor, like GTK, Qt and browsers")
        .gated(),
        group(
            "Advanced",
            vec![text(&["keyboard", "xkb", "rules"], "Rules File")],
        ),
    ]
}

fn startup() -> Vec<Group> {
    vec![
        group(
            "Session",
            vec![flag(
                &["restore-apps"],
                "Restore Apps From the Last Session",
                "Starts the apps that were open when jff last ran and puts their windows back on their display and workspace. Read at startup",
                false,
            )],
        ),
        group("", Vec::new()).lists(vec![TextList {
            parent: &[],
            name: "autostart",
            title: "Programs",
            description: "Started with jff. Write the program first, then its arguments",
            item: "Program",
            add: "Add a Program and Its Arguments",
            words: true,
            numbers: false,
            layers: false,
        }]),
        group("", Vec::new()).lists(vec![TextList {
            description: "Run through the shell, so pipes and variables work",
            ..list(
                &[],
                "sh-autostart",
                "Shell Commands",
                "Command",
                "Add a Command Line",
            )
        }]),
    ]
}

fn system() -> Vec<Group> {
    const LEVELS: &[(&str, &str)] = &[
        ("error", "Error"),
        ("warn", "Warning"),
        ("info", "Info"),
        ("debug", "Debug"),
        ("trace", "Trace"),
    ];
    vec![
        group(
            "Screenshots",
            vec![
                text(&["screenshot", "path"], "Screenshot Folder"),
                flag(
                    &["screenshot", "include-cursor"],
                    "Include the Pointer",
                    "",
                    false,
                ),
                flag(
                    &["screenshot", "copy-to-clipboard"],
                    "Copy to the Clipboard",
                    "",
                    true,
                ),
            ],
        ),
        group(
            "Clipboard",
            vec![
                enable(&["clipboard"], "Keep Copies After an App Closes", false),
                int(
                    &["clipboard", "history"],
                    "History Size",
                    "How many copies are kept, 1 is only the latest",
                    1,
                    500,
                    1,
                ),
                int(
                    &["clipboard", "max-size"],
                    "Largest Copy",
                    "In MiB. A bigger copy is not kept",
                    1,
                    256,
                    8,
                ),
                pick(
                    &["clipboard", "preview"],
                    "Text Preview",
                    "What the history list shows. Automatic is off with one copy and masked with more",
                    &[("full", "Full"), ("mask", "Mask Secrets"), ("off", "Off")],
                    "Automatic",
                ),
            ],
        )
        .gated(),
        group(
            "Power",
            vec![
                choice(
                    &["power-key"],
                    "Power Button",
                    "System leaves it to logind. Needs systemd-inhibit and systemctl",
                    &[
                        ("suspend", "Suspend"),
                        ("power-off", "Power Off"),
                        ("ignore", "Do Nothing"),
                        ("system", "System Default"),
                    ],
                    "suspend",
                ),
                int(
                    &["dpms-timeout"],
                    "Turn Displays Off After",
                    "Seconds without keyboard, mouse, touch or tablet input before the displays switch off, up to 86400. Any such input switches them on again. Reset leaves it off",
                    0,
                    86_400,
                    300,
                )
                .optional(),
                flag(
                    &["dpms-timeout-per-output"],
                    "Turn Displays Off Separately",
                    "Count the timeout display by display: one goes dark while the others stay lit, and only input for it wakes it. Leave it off if a display shows an app that never inhibits idle",
                    false,
                ),
            ],
        ),
        group(
            "Recovery",
            vec![flag(
                &["end-session-on-deadlock"],
                "Restart jff When It Hangs",
                "When the screen has stood still for about 15 seconds for good. Apps without Keep Running close, unsaved work too",
                false,
            )],
        ),
        group(
            "Graphics Card",
            vec![text(&["render-device"], "Device Path, Read at Startup")],
        )
        .described("A path like /dev/dri/card1, the primary card when empty"),
        group(
            "Logging",
            vec![
                flag(&["log", "enable"], "Write a Log File", "", false),
                text(&["log", "path"], "File or Folder"),
                choice(&["log", "level"], "Level", "", LEVELS, "info"),
            ],
        )
        .described("A path that ends with / is a folder")
        .gated(),
    ]
}

/// The groups for one `output "NAME" { }`, relative to that node. The first group carries the
/// display's name and model, the caller sets its title.
pub fn output_groups() -> Vec<Group> {
    const SYNC: &[(&str, &str)] = &[
        ("off", "Off"),
        ("fullscreen", "Fullscreen Only"),
        ("always", "Always"),
    ];
    const TONE_MAP: &[(&str, &str)] = &[("knee", "Knee"), ("bt2390", "BT.2390")];
    const TRANSFORM: &[(&str, &str)] = &[
        ("90", "Rotate 90° Counter-Clockwise"),
        ("180", "Rotate 180°"),
        ("270", "Rotate 270° Counter-Clockwise"),
        ("flipped", "Flip"),
        ("flipped-90", "Flip and Rotate 90°"),
        ("flipped-180", "Flip and Rotate 180°"),
        ("flipped-270", "Flip and Rotate 270°"),
    ];
    const SDR_TRANSFER: &[(&str, &str)] = &[("srgb", "sRGB"), ("gamma22", "Gamma 2.2")];
    const GAMUT_MAP: &[(&str, &str)] = &[("compress", "Compress"), ("clip", "Clip")];
    const SPLIT: &[(&str, &str)] = &[
        ("auto", "Automatic"),
        ("horizontal", "Side by Side"),
        ("vertical", "One Above the Other"),
    ];
    vec![
        group(
            "Display",
            vec![
                field(
                    &["mode"],
                    "Resolution and Refresh Rate",
                    "Automatic picks the display's preferred mode",
                    Kind::Mode,
                ),
                field(
                    &["scale"],
                    "Scale",
                    "Makes everything larger, handy on a high-resolution display",
                    Kind::Scale,
                ),
                pick(
                    &["transform"],
                    "Orientation",
                    "For a display that is mounted sideways or upside down",
                    TRANSFORM,
                    "Landscape",
                ),
                choice(
                    &["adaptive-sync"],
                    "Variable Refresh Rate",
                    "Follows what is on screen, if the display can",
                    SYNC,
                    "fullscreen",
                ),
                field(
                    &["off"],
                    "Turn Off This Display",
                    "It stays connected but shows nothing",
                    Kind::Presence,
                ),
            ],
        ),
        group(
            "Position",
            vec![
                field(
                    &["position"],
                    "Position",
                    "Top-left corner on the shared desktop. Drag the displays above to set it",
                    Kind::Pair {
                        min: -100_000,
                        max: 100_000,
                        default: (0, 0),
                    },
                ),
                pick(
                    &["split"],
                    "Container Split",
                    "Needs tiling containers",
                    SPLIT,
                    "Default",
                ),
            ],
        ),
        group(
            "HDR",
            vec![
                flag(
                    &["hdr"],
                    "High Dynamic Range",
                    "Signals HDR10 when the display and cable can do it, and stays SDR when they can't",
                    false,
                ),
                int(
                    &["sdr-white"],
                    "SDR White",
                    "Brightness of SDR white, in cd/m². Lower it for more room for highlights",
                    10,
                    1000,
                    203,
                )
                .optional(),
                choice(
                    &["sdr-transfer"],
                    "SDR Decoding",
                    "How SDR windows are read. Gamma 2.2 gives the darker darks most SDR displays show",
                    SDR_TRANSFER,
                    "srgb",
                ),
                int(
                    &["hdr-peak"],
                    "Peak Brightness",
                    "In cd/m², used instead of the one the display reports",
                    100,
                    10_000,
                    400,
                )
                .optional(),
                float(
                    &["hdr-min-luminance"],
                    "Black Level",
                    "Black of the panel in cd/m², used instead of the one the display reports",
                    (0.0, 1.0, 0.01, 3),
                    0.0,
                )
                .optional(),
                choice(
                    &["hdr-tone-map"],
                    "Tone Mapping",
                    "How highlights brighter than the display can show are rolled off",
                    TONE_MAP,
                    "knee",
                ),
                flag(
                    &["hdr-content-metadata"],
                    "Use Content Brightness",
                    "Fits the roll-off to the peak the content states",
                    true,
                ),
                choice(
                    &["hdr-gamut-map"],
                    "Out-of-Gamut Colors",
                    "Compress moves colors the display can't show toward gray, Clip cuts each channel. Needs the display's primaries",
                    GAMUT_MAP,
                    "compress",
                ),
            ],
        )
        .described("Needs an HDR display and a cable that carries it")
        .gated(),
        group(
            "Picture",
            vec![
                float(
                    &["hdr-contrast"],
                    "Contrast",
                    "Around SDR white. Above 1 darks go down and highlights go up",
                    (0.5, 2.0, 0.05, 2),
                    1.0,
                )
                .optional(),
                float(
                    &["hdr-black-level"],
                    "Shadow Lift",
                    "Light added to the shadows in cd/m². A negative value crushes them",
                    (-5.0, 5.0, 0.1, 2),
                    0.0,
                )
                .optional(),
                float(
                    &["hdr-saturation"],
                    "Saturation",
                    "Color intensity, brightness is kept. 0 is gray",
                    (0.0, 2.0, 0.05, 2),
                    1.0,
                )
                .optional(),
                field(
                    &["hdr-white-balance"],
                    "White Balance",
                    "Gain of red, green and blue. Lower blue for a warmer picture",
                    Kind::Triple {
                        min: 0.5,
                        max: 1.5,
                        step: 0.01,
                        default: [1.0, 1.0, 1.0],
                    },
                ),
            ],
        )
        .described("Fine tuning for HDR, only used while HDR is on"),
        group(
            "Color",
            vec![
                text(&["icc-profile"], "ICC Profile Path"),
                flag(&["color-management"], "Color Managed", "", true),
            ],
        ),
        group(
            "Games on This Display",
            vec![
                field(
                    &["content-type-hint"],
                    "Game Content Type",
                    "Tells the monitor it's showing a game in fullscreen games",
                    Kind::Presence,
                ),
            ],
        ),
    ]
}

/// A part of one `window-rule { }`, shown as a folded section of the rule.
pub struct RuleSection {
    pub title: &'static str,
    pub subtitle: &'static str,
    /// Starts unfolded.
    pub open: bool,
    pub fields: Vec<Field>,
    /// Ends with the “Or Any of These” list (the `any { }` of the rule).
    pub any: bool,
}

/// The rows of one `window-rule { }`, relative to that node, in sections. Only the first
/// `match` line gets edited (and the alternatives of `any { }`, which rules.rs adds after the
/// fields of the first section), a rule with several `match` lines keeps the rest untouched. rules.rs gives the
/// app id, title, tag, display and container rows their pickers, the others are plain rows.
pub fn rule_sections() -> Vec<RuleSection> {
    const CONTENT: &[(&str, &str)] = &[
        ("game", "Game"),
        ("video", "Video"),
        ("photo", "Photo"),
        ("none", "Ignore What the App Says"),
    ];
    vec![
        RuleSection {
            title: "Keep Running",
            subtitle: "The app stays open when jff restarts or crashes",
            open: false,
            any: false,
            fields: vec![
                flag(
                    &["keep-alive"],
                    "Keep Running if jff Restarts",
                    "Only for apps opened after this is on",
                    false,
                ),
                field(&["match"], "Program", "", Kind::Text).prop("process"),
            ],
        },
        RuleSection {
            title: "Which Windows",
            subtitle: "Every line has to fit. With none, the rule fits every window",
            open: true,
            any: true,
            fields: vec![
                field(&["match"], "App", "Pick one of the open windows, or type its app id", Kind::Text)
                    .prop("app-id"),
                field(
                    &["match"],
                    "Title Contains",
                    "A window whose title has this text in it",
                    Kind::Text,
                )
                .prop("title"),
                field(
                    &["match"],
                    "Tag",
                    "The tag an app set, or one a rule gave the window",
                    Kind::Text,
                )
                .prop("tag"),
                field(
                    &["match"],
                    "Program",
                    "The name of the app's program",
                    Kind::Text,
                )
                .prop("process"),
                field(
                    &["match"],
                    "Not This App",
                    "Every window but the ones of this app",
                    Kind::Text,
                )
                .prop("not-app-id"),
                field(
                    &["match"],
                    "Title Doesn't Contain",
                    "A window whose title does not have this text in it",
                    Kind::Text,
                )
                .prop("not-title"),
                field(
                    &["match"],
                    "Doesn't Have Tag",
                    "A window without this tag",
                    Kind::Text,
                )
                .prop("not-tag"),
                field(
                    &["match"],
                    "Not This Program",
                    "Every window but the ones of this program",
                    Kind::Text,
                )
                .prop("not-process"),
                field(
                    &["match"],
                    "Dialogs",
                    "Whether the window is a dialog of another window",
                    Kind::Tri { unset: "Any Window" },
                )
                .prop("dialog"),
                field(
                    &["match"],
                    "Restored Windows",
                    "Whether the window was put back by Restore Apps",
                    Kind::Tri { unset: "Any Window" },
                )
                .prop("restored"),
            ],
        },
        RuleSection {
            title: "Where It Opens",
            subtitle: "Display, workspace and container",
            open: false,
            any: false,
            fields: vec![
                text(&["open-on-output"], "Display"),
                int(
                    &["open-workspace"],
                    "Workspace",
                    "The workspace of that display the window opens on",
                    1,
                    64,
                    1,
                )
                .optional(),
                text(&["open-in-container"], "Open in Container"),
            ],
        },
        RuleSection {
            title: "Size and Position",
            subtitle: "How big the window is and where",
            open: false,
            any: false,
            fields: vec![
                field(
                    &["open-maximized"],
                    "Open Maximized",
                    "",
                    Kind::Tri { unset: "Default" },
                ),
                field(
                    &["open-size"],
                    "Open Size",
                    "Width and height in pixels",
                    Kind::Pair {
                        min: 1,
                        max: 16_384,
                        default: (800, 600),
                    },
                ),
                field(
                    &["open-position"],
                    "Open Position",
                    "From the top left of its display, the window floats",
                    Kind::Pair {
                        min: 0,
                        max: 16_384,
                        default: (0, 0),
                    },
                ),
                flag(
                    &["open-centered"],
                    "Open Centered",
                    "In the middle of its display, the window floats",
                    false,
                ),
                flag(
                    &["floating"],
                    "Floating",
                    "The window keeps its own size instead of tiling",
                    false,
                ),
            ],
        },
        RuleSection {
            title: "Appearance and Behavior",
            subtitle: "Set when the window opens",
            open: false,
            any: false,
            fields: vec![
                float(
                    &["opacity"],
                    "Opacity",
                    "From 0 (invisible) to 1. Its blur stays as strong as it is",
                    (0.0, 1.0, 0.05, 2),
                    1.0,
                )
                .optional(),
                flag(
                    &["always-on-top"],
                    "Always on Top",
                    "Stays above the other windows, even a fullscreen one",
                    false,
                ),
                flag(
                    &["sticky"],
                    "On Every Workspace",
                    "Shown on every workspace of its display",
                    false,
                ),
                flag(
                    &["live-suggest"],
                    "Live Spell Suggestions",
                    "Asks for suggestions by itself when typing pauses. Needs Spell Suggestions on the Keyboard page",
                    false,
                ),
                pick(
                    &["content-type"],
                    "Content Type",
                    "Lets a monitor that supports it pick a game, video or photo mode, which X11 and Proton windows can't ask for",
                    CONTENT,
                    "Whatever the App Says",
                ),
                text(&["tag"], "Give the Window a Tag"),
            ],
        },
        RuleSection {
            title: "Screen Sharing",
            subtitle: "What others see of this window",
            open: false,
            any: false,
            fields: vec![flag(
                &["hide-from-capture"],
                "Hide From Screen Sharing",
                "A black box in calls, recordings and screenshot apps. You still see it, and jff's own screenshots have it",
                false,
            )],
        },
        RuleSection {
            title: "Own Titlebar",
            subtitle: "For an app that draws its titlebar above the window, like kitty",
            open: false,
            any: false,
            fields: vec![
                int(
                    &["csd-height"],
                    "Titlebar Height",
                    "In pixels, 38 for kitty. Needed by the two rows below",
                    1,
                    400,
                    38,
                )
                .optional(),
                float(
                    &["csd-opacity"],
                    "Titlebar Opacity",
                    "From 0 (invisible) to 1",
                    (0.0, 1.0, 0.05, 2),
                    1.0,
                )
                .optional(),
                flag(&["csd-blur"], "Blur Behind the Titlebar", "", false),
            ],
        },
        RuleSection {
            title: "Render Size and Upscaling",
            subtitle: "Draw the window smaller and scale it up",
            open: false,
            any: false,
            fields: vec![
                field(
                    &["scale-resolution"],
                    "Render Resolution",
                    "Width and height the window is drawn at. Use this or Render Scale, not both",
                    Kind::Pair {
                        min: 1,
                        max: 16_384,
                        default: (1280, 720),
                    },
                ),
                float(
                    &["scale-factor"],
                    "Render Scale",
                    "The window is drawn at this fraction of its size, 0.1 to 2, like 0.67. Use this or Render Resolution, not both",
                    (0.1, 2.0, 0.01, 2),
                    0.67,
                )
                .optional(),
                pick(
                    &["scale-aspect"],
                    "Aspect Ratio",
                    "How the smaller picture fills the window. Needs a Render Resolution or Render Scale",
                    &[
                        ("fit", "Fit"),
                        ("stretch", "Stretch"),
                        ("fill", "Fill"),
                        ("integer", "Integer Steps"),
                    ],
                    "Default",
                ),
                pick(
                    &["scale-filter"],
                    "Scaling Filter",
                    "Needs a Render Resolution or Render Scale",
                    &[
                        ("linear", "Linear"),
                        ("nearest", "Nearest"),
                        ("fsr1", "FSR 1"),
                        ("cas", "CAS"),
                    ],
                    "Default",
                ),
                int(
                    &["scale-sharpness"],
                    "Sharpness",
                    "0 to 100. Needs a Render Resolution or Render Scale",
                    0,
                    100,
                    50,
                )
                .optional(),
            ],
        },
        RuleSection {
            title: "Frame Rate",
            subtitle: "Limit or declare the window's frame rate",
            open: false,
            any: false,
            fields: vec![
                int(
                    &["fps-limit"],
                    "Frame Rate Limit",
                    "The most frames a second the window is asked to draw, 1 to 1000",
                    1,
                    1000,
                    60,
                )
                .optional(),
                field(
                    &["content-frame-rate"],
                    "Content Frame Rate",
                    "The rate the window's content is shown at: auto, or a rate from 1 to 1000, like 23.976 or 60",
                    Kind::Text,
                ),
            ],
        },
        RuleSection {
            title: "HDR",
            subtitle: "Only on a display with HDR on",
            open: false,
            any: false,
            fields: vec![
                int(
                    &["sdr-white"],
                    "SDR White",
                    "Brightness of this window's SDR white, in cd/m². A game can be brighter than the desktop",
                    10,
                    1000,
                    300,
                )
                .optional(),
                field(
                    &["sdr"],
                    "Read as sRGB",
                    "Shows the window as plain sRGB whatever color its app tagged it with",
                    Kind::Tri { unset: "Default" },
                ),
            ],
        },
    ]
}

/// Which block of `input { }` the rows are for.
#[derive(Clone, Copy, PartialEq)]
pub enum DeviceBlock {
    Touchpad,
    Mouse,
    /// One `device "NAME"`: everything.
    Device,
}

/// Rows for `input { touchpad }`, `input { mouse }` or one `input { device "NAME" }`,
/// relative to that node. A row left on Device Default removes its line.
pub fn device_fields(block: DeviceBlock) -> Vec<Field> {
    const TAP_MAP: &[(&str, &str)] = &[
        (
            "left-right-middle",
            "One Finger Left, Two Right, Three Middle",
        ),
        (
            "left-middle-right",
            "One Finger Left, Two Middle, Three Right",
        ),
    ];
    const ACCEL: &[(&str, &str)] = &[("adaptive", "Adaptive"), ("flat", "Flat")];
    const SCROLL: &[(&str, &str)] = &[
        ("two-finger", "Two Fingers"),
        ("edge", "Edge"),
        ("on-button-down", "While Holding a Button"),
        ("none", "Off"),
    ];
    const SCROLL_BUTTON: &[(&str, &str)] = &[
        ("left", "Left"),
        ("right", "Right"),
        ("middle", "Middle"),
        ("side", "Side"),
        ("extra", "Extra"),
        ("forward", "Forward"),
        ("back", "Back"),
    ];
    const CLICK: &[(&str, &str)] = &[
        ("button-areas", "Button Areas"),
        ("clickfinger", "Number of Fingers"),
    ];
    let touchpad = block != DeviceBlock::Mouse;
    let mut rows = Vec::new();
    if touchpad {
        rows.push(tri(
            &["tap"],
            "Tap to Click",
            "On when not set, for a touchpad",
        ));
        rows.push(pick(
            &["tap-button-map"],
            "Tap Buttons",
            "Which button one, two and three finger taps press",
            TAP_MAP,
            "Device Default",
        ));
        rows.push(tri(
            &["drag"],
            "Tap and Drag",
            "Tap, then touch and move to drag",
        ));
        rows.push(tri(
            &["disable-while-typing"],
            "Disable While Typing",
            "Ignore touches while typing",
        ));
        rows.push(pick(
            &["click-method"],
            "Click Method",
            "How a press on the pad becomes a left, right or middle click",
            CLICK,
            "Device Default",
        ));
        rows.push(tri(
            &["disable-on-external-mouse"],
            "Disable With an External Mouse",
            "Send nothing while a mouse is plugged in",
        ));
    }
    rows.push(tri(
        &["natural-scroll"],
        "Natural Scrolling",
        "Content follows the fingers",
    ));
    rows.push(
        float(
            &["accel-speed"],
            "Pointer Speed",
            "From -1 (slowest) to 1 (fastest)",
            (-1.0, 1.0, 0.1, 2),
            0.0,
        )
        .optional(),
    );
    rows.push(pick(
        &["accel-profile"],
        "Acceleration",
        "Flat moves the pointer the same distance whatever the speed",
        ACCEL,
        "Device Default",
    ));
    rows.push(pick(
        &["scroll-method"],
        "Scroll Method",
        "",
        SCROLL,
        "Device Default",
    ));
    rows.push(pick(
        &["scroll-button"],
        "Scroll Button",
        "The button held for scrolling with While Holding a Button. A numeric code written by hand is kept until this is changed",
        SCROLL_BUTTON,
        "Device Default",
    ));
    rows.push(tri(
        &["middle-emulation"],
        "Middle Click Emulation",
        "Both buttons together are a middle click",
    ));
    rows.push(tri(
        &["left-handed"],
        "Left-Handed",
        "Swap the left and right buttons",
    ));
    rows.push(tri(&["off"], "Turn Off This Device", "Send nothing at all"));
    rows
}

pub fn touchpad_groups() -> Vec<Group> {
    vec![Group {
        title: "Touchpad",
        description: "Applies to every touchpad. A row on Device Default keeps what the touchpad does on its own",
        fields: device_fields(DeviceBlock::Touchpad),
        lists: Vec::new(),
        gated: false,
    }]
}

pub fn mouse_groups() -> Vec<Group> {
    vec![Group {
        title: "Mouse",
        description: "Applies to every other pointer device: mice, trackballs and pointing sticks",
        fields: device_fields(DeviceBlock::Mouse),
        lists: Vec::new(),
        gated: false,
    }]
}

/// The `tiling-containers` switch, and the `tabs { }` strip of a container shown as tabs.
pub fn container_groups() -> Vec<Group> {
    const TAB_STYLE: &[(&str, &str)] = &[("flat", "Flat"), ("glass", "Glass")];
    const TAB_POSITION: &[(&str, &str)] = &[
        ("left", "Left"),
        ("right", "Right"),
        ("top", "Top"),
        ("bottom", "Bottom"),
    ];
    vec![group(
        "Tiling Containers",
        vec![flag(
            &["tiling-containers"],
            "Tiling Containers",
            "Groups of windows that tile among themselves. Needed by container rules, Open in Container, tabs and the container shortcuts",
            true,
        ),
        flag(
            &["remember-container-layouts"],
            "Remember Layouts",
            "Windows tiled together again get the arrangement they had, until jff ends",
            false,
        ),
        flag(
            &["hide-behind-containers"],
            "Hide Windows Behind a Container",
            "While a container has the keyboard, the gaps between its tiles show the wallpaper",
            true,
        )],
    ),
    group(
        "Tabs",
        vec![
            choice(
                &["tabs", "style"],
                "Style",
                "Flat is one strip. Glass gives each tab a card of its own",
                TAB_STYLE,
                "flat",
            ),
            choice(
                &["tabs", "position"],
                "Position",
                "Which side of the container the strip of tabs is on",
                TAB_POSITION,
                "left",
            ),
            int(
                &["tabs", "height"],
                "Tab Height",
                "In pixels. The height of one tab, and of the strip when it is on the top or the bottom",
                12,
                800,
                34,
            )
            .optional(),
            int(
                &["tabs", "width"],
                "Tab Width",
                "In pixels. The most a tab gets along the top or the bottom, and the width of the strip on the left or the right",
                12,
                800,
                220,
            )
            .optional(),
            int(
                &["tabs", "gap"],
                "Gap",
                "In pixels, between the strip and the window",
                0,
                64,
                0,
            )
            .optional(),
            int(
                &["tabs", "radius"],
                "Corner Radius",
                "In pixels, the corners of a tab",
                0,
                64,
                6,
            )
            .optional(),
            color(&["tabs", "background"], "Strip", "#14171fcc").optional(),
            color(&["tabs", "active"], "Tab of the Focused Window", "#38486dff").optional(),
            color(&["tabs", "inactive"], "Other Tabs", "#f2f2f70d").optional(),
            color(&["tabs", "text"], "Title on the Focused Tab", "#f2f2f7ff").optional(),
            color(&["tabs", "inactive-text"], "Title on the Others", "#a3a3b2ff").optional(),
            color(&["tabs", "urgent"], "Tab Asking for Attention", "#ff6b35ff").optional(),
        ],
    )
    .described(
        "A container shown as tabs: one window fills it and a strip lists them all. Snap a window to the bottom edge, or use the Container Tabs shortcut, to turn it on or off. Needs Tiling Containers. The colors are those of the flat style",
    ),
    group(
        "Glass Tabs",
        vec![
            color(&["tabs", "glass", "active"], "Card of the Focused Window", "#858cad80").optional(),
            color(&["tabs", "glass", "inactive"], "Other Cards", "#12121c8c").optional(),
            color(&["tabs", "glass", "active-rim"], "Line Around the Focused Card", "#ffffff9e").optional(),
            color(&["tabs", "glass", "rim"], "Line Around the Others", "#ffffff24").optional(),
            color(&["tabs", "glass", "text"], "Title on the Focused Card", "#ffffffff").optional(),
            color(&["tabs", "glass", "inactive-text"], "Title on the Others", "#e8ebf5ff").optional(),
        ],
    )
    .described("The colors of the glass style")]
}

/// Rows for one `container-rule { }`, relative to that node.
pub fn container_rule_fields() -> Vec<Field> {
    vec![
        field(&["match"], "Match App ID", "", Kind::Text).prop("app-id"),
        field(&["match"], "Match Title", "", Kind::Text).prop("title"),
        field(&["match"], "Match Tag", "", Kind::Text).prop("tag"),
        text(&["name"], "Container Name"),
        text(&["layout"], "Saved Layout to Apply"),
        pick(
            &["mode"],
            "Open Windows Into the Container",
            "Windows that fit go to the container with this name, which starts as tabs or tiled when there is none. Needs a name",
            CONTAINER_RULE_MODES,
            "Only Name It",
        ),
    ]
}

pub const CONTAINER_RULE_MODES: &[(&str, &str)] = &[("tabs", "As Tabs"), ("tiling", "Tiled")];

pub const LAYOUT_RULE_MODES: &[(&str, &str)] = &[
    ("auto", "Automatic"),
    ("tiling", "Tiled"),
    ("tabs", "Tabs"),
    ("stacked", "Plain Windows"),
];

/// The most workspaces jff has, which is what `match workspace` goes up to.
pub const MAX_WORKSPACES: usize = 64;

/// Rows for one `layout-rule { }` that are plain fields, relative to that node. The two matches
/// are built by hand, since the workspace needs the output.
pub fn layout_rule_fields() -> Vec<Field> {
    vec![choice(
        &["mode"],
        "New Windows",
        "Automatic joins the container that has the keyboard. Tiled and Tabs start or join the container of the workspace. Plain Windows never join one. Tiled and Tabs need Tiling Containers",
        LAYOUT_RULE_MODES,
        "auto",
    )]
}

/// Rows for one `key` of `keyboard { tap-hold { } }`, relative to that node.
pub fn tap_hold_key_fields() -> Vec<Field> {
    vec![
        text(&["tap"], "Key Sent on a Tap, the Key Itself When Empty"),
        text(&["hold"], "Key Held While Held"),
        text(&["hold-layer"], "Layer Held While Held"),
        int(
            &["term-ms"],
            "Hold Time",
            "Milliseconds before a press counts as a hold. Too low and a game's jump key turns into a hold",
            20,
            2_000,
            200,
        )
        .optional(),
    ]
}

/// Rows for one `touchscreen` of `input { }`, relative to that node.
pub fn touchscreen_fields() -> Vec<Field> {
    vec![text(&["map-to-output"], "Display, like DP-1")]
}

/// Rows for the cursor.
pub fn cursor_groups() -> Vec<Group> {
    vec![group(
        "Cursor",
        vec![
            text(&["cursor", "theme"], "Theme"),
            int(
                &["cursor", "size"],
                "Size",
                "In pixels. Falls back to $XCURSOR_SIZE, then 24. An app that is already open keeps the size it read at its start",
                1,
                512,
                24,
            )
            .optional(),
            flag(
                &["cursor", "hide-when-typing"],
                "Hide While Typing",
                "Back when the pointer moves",
                false,
            ),
            int(
                &["cursor", "hide-after-ms"],
                "Hide After Resting",
                "Milliseconds the pointer rests before it hides, 0 for never",
                0,
                600_000,
                0,
            ),
            int(
                &["cursor", "hide-after-idle"],
                "Hide While Fullscreen",
                "Seconds the pointer rests before it hides, only while the focused window is fullscreen. 0 for never",
                0,
                3_600,
                0,
            ),
        ],
    )
    .described("The theme is an XCursor folder name from ~/.icons or /usr/share/icons, and falls back to $XCURSOR_THEME, then default")]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_group_has_exactly_one_place() {
        let mut placed: Vec<&str> = Vec::new();
        for page in build() {
            let Body::Tabs(tabs) = page.body else {
                continue;
            };
            for section in tabs.into_iter().flat_map(|t| t.columns).flatten() {
                if let Section::Rows(groups) = section {
                    placed.extend(groups.iter().map(|g| g.title).filter(|t| !t.is_empty()));
                }
            }
        }
        let mut all: Vec<&str> = [
            appearance(),
            theme(),
            effects(),
            multitasking(),
            keyboard(),
            system(),
        ]
        .into_iter()
        .chain([startup(), cursor_groups(), container_groups()])
        .flatten()
        .map(|g| g.title)
        .filter(|t| !t.is_empty())
        .collect();
        placed.sort_unstable();
        all.sort_unstable();
        assert_eq!(placed, all);
    }
}
