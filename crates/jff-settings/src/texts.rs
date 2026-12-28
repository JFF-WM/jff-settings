//! Checks that `po/` has every text the window can show.
//!
//! After adding or changing one, `cargo test -p jff-settings` lists what is missing, ready to be
//! put into the `.po` file and translated.

use jff_settings_core::actions::ACTIONS;
use jff_settings_core::i18n::parse;
use std::collections::BTreeSet;

use crate::pages::{self, Body, DeviceBlock, Field, Group, Kind, Section};
use crate::{displays, heading, rules, TITLE};

const PO: &str = include_str!("../../../po/pt_BR.po");
const SOURCES: &[&str] = &[
    include_str!("displays.rs"),
    include_str!("extras.rs"),
    include_str!("keyboard.rs"),
    include_str!("lists.rs"),
    include_str!("main.rs"),
    include_str!("rules.rs"),
    include_str!("widgets.rs"),
    include_str!("../../jff-settings-core/src/actions.rs"),
    include_str!("../../jff-settings-core/src/lib.rs"),
];

type Texts = BTreeSet<String>;

fn add(texts: &mut Texts, found: &[&str]) {
    texts.extend(
        found
            .iter()
            .filter(|t| !t.is_empty())
            .map(|t| (*t).to_owned()),
    );
}

/// The literals inside `tr("…")` and `trf!("…", …)`.
fn from_source(texts: &mut Texts, source: &str) {
    for call in ["tr(", "trf!("] {
        for (at, _) in source.match_indices(call) {
            // not the end of another name, like Str(
            if source[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let Some(rest) = source[at + call.len()..].trim_start().strip_prefix('"') else {
                continue;
            };
            let mut text = String::new();
            let mut chars = rest.chars();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => match chars.next() {
                        Some('n') => text.push('\n'),
                        Some('\n') => panic!("a text goes on one line: {text}"),
                        Some(other) => text.push(other),
                        None => {}
                    },
                    c => text.push(c),
                }
            }
            texts.insert(text);
        }
    }
}

fn from_fields(texts: &mut Texts, fields: &[Field]) {
    for field in fields {
        add(texts, &[field.title, field.subtitle]);
        match &field.kind {
            Kind::Tri { unset } => add(texts, &[unset]),
            Kind::Choice { options, .. } => options.iter().for_each(|o| add(texts, &[o.1])),
            Kind::Pick { options, unset } => {
                add(texts, &[unset]);
                options.iter().for_each(|o| add(texts, &[o.1]));
            }
            _ => {}
        }
    }
}

fn from_groups(texts: &mut Texts, groups: &[Group]) {
    for group in groups {
        add(texts, &[group.title, group.description]);
        from_fields(texts, &group.fields);
        for list in &group.lists {
            add(texts, &[list.title, list.description, list.item, list.add]);
        }
    }
}

fn all() -> Texts {
    let mut texts = Texts::new();
    add(&mut texts, &[TITLE]);
    for source in SOURCES {
        from_source(&mut texts, source);
    }
    for page in pages::build() {
        add(&mut texts, &[page.title, page.keywords]);
        add(&mut texts, &[heading(page.id).unwrap_or_default()]);
        let Body::Tabs(tabs) = page.body else {
            continue;
        };
        for tab in tabs {
            add(&mut texts, &[tab.title, tab.keywords]);
            for section in tab.columns.iter().flatten() {
                if let Section::Rows(groups) | Section::At(_, groups) = section {
                    from_groups(&mut texts, groups);
                }
            }
        }
    }
    for groups in [
        pages::output_groups(),
        pages::color_groups(),
        pages::gaming_groups(),
        pages::keyboard_text_fallback(),
    ] {
        from_groups(&mut texts, &groups);
    }
    for section in pages::rule_sections() {
        add(&mut texts, &[section.title, section.subtitle]);
        from_fields(&mut texts, &section.fields);
    }
    for fields in [
        pages::device_fields(DeviceBlock::Device),
        pages::container_rule_fields(),
        pages::layout_rule_fields(),
        pages::tap_hold_key_fields(),
        pages::touchscreen_fields(),
    ] {
        from_fields(&mut texts, &fields);
    }
    for (_, title, _) in displays::TABS {
        add(&mut texts, &[title]);
    }
    for (_, title) in rules::ALTERNATIVE_ROWS {
        add(&mut texts, &[title]);
    }
    for (name, _) in ACTIONS {
        add(&mut texts, &[name]);
    }
    texts
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// The `{names}` in a text.
fn names(text: &str) -> BTreeSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|rest| Some(rest.split_once('}')?.0))
        .collect()
}

#[test]
fn every_text_is_translated() {
    let (texts, po) = (all(), parse(PO));
    let missing: Vec<String> = texts
        .iter()
        .filter(|text| !po.contains_key(*text))
        .map(|text| format!("msgid \"{}\"\nmsgstr \"\"\n", escaped(text)))
        .collect();
    assert!(
        missing.is_empty(),
        "{} texts have no translation in po/pt_BR.po:\n\n{}",
        missing.len(),
        missing.join("\n")
    );
    let unused: Vec<&String> = po.keys().filter(|id| !texts.contains(*id)).collect();
    assert!(
        unused.is_empty(),
        "nothing shows these any more: {unused:#?}"
    );
}

#[test]
fn translations_keep_the_names() {
    for (id, text) in parse(PO) {
        assert_eq!(names(&id), names(&text), "{id}");
    }
}
