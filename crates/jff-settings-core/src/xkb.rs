//! The keyboard layouts, variants, models and options the system knows, read from the XKB
//! registry (`rules/evdev.xml` of xkeyboard-config) so the settings can offer them as lists
//! instead of asking for names to be typed.
//!
//! The registry is looked up in `$XKB_CONFIG_ROOT`, then the places distributions put it. No
//! XML library: the file is regular enough for a small scanner, and what we don't know is
//! skipped.

use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// What goes in the config: `br`, `abnt2`, `caps:escape`.
    pub name: String,
    /// What a person reads: `Portuguese (Brazil)`.
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub item: Item,
    pub variants: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptionGroup {
    pub item: Item,
    /// False when only one option of the group makes sense at a time.
    pub multiple: bool,
    pub options: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registry {
    pub models: Vec<Item>,
    pub layouts: Vec<Layout>,
    pub groups: Vec<OptionGroup>,
}

impl Registry {
    /// The registry for the rules file `rules` (`evdev` unless the config says otherwise),
    /// `None` when none can be found or it holds no layouts.
    pub fn load(rules: &str) -> Option<Registry> {
        let rules = if rules.is_empty() { "evdev" } else { rules };
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Some(root) = std::env::var_os("XKB_CONFIG_ROOT").filter(|r| !r.is_empty()) {
            roots.push(root.into());
        }
        for root in [
            "/usr/share/X11/xkb",
            "/usr/share/xkeyboard-config-2",
            "/usr/local/share/X11/xkb",
            "/run/current-system/sw/share/X11/xkb",
        ] {
            roots.push(root.into());
        }
        for root in roots {
            for name in [rules, "evdev", "base"] {
                let path = root.join("rules").join(format!("{name}.xml"));
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let registry = Registry::parse(&text);
                    if !registry.layouts.is_empty() {
                        return Some(registry);
                    }
                }
            }
        }
        None
    }

    pub fn parse(xml: &str) -> Registry {
        let mut registry = Registry::default();
        let mut stack: Vec<String> = Vec::new();
        let mut rest = xml;
        while let Some(open) = rest.find('<') {
            let text = &rest[..open];
            rest = &rest[open..];
            if !text.trim().is_empty() {
                registry.text(&stack, &decode(text.trim()));
            }
            // comments, the XML declaration and the DOCTYPE have no meaning for us
            if let Some(after) = rest.strip_prefix("<!--") {
                match after.find("-->") {
                    Some(end) => rest = &after[end + 3..],
                    None => break,
                }
                continue;
            }
            let Some(close) = rest.find('>') else { break };
            let tag = &rest[1..close];
            rest = &rest[close + 1..];
            if tag.starts_with('?') || tag.starts_with('!') {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                let name = name.trim();
                if stack.last().map(String::as_str) == Some(name) {
                    stack.pop();
                }
                continue;
            }
            let self_closing = tag.ends_with('/');
            let tag = tag.trim_end_matches('/');
            let name = tag.split_whitespace().next().unwrap_or_default();
            registry.start(&stack, name, tag);
            if !self_closing {
                stack.push(name.to_owned());
            }
        }
        registry
            .layouts
            .sort_by_key(|l| l.item.description.to_lowercase());
        for layout in &mut registry.layouts {
            layout
                .variants
                .sort_by_key(|v| v.description.to_lowercase());
        }
        registry
    }

    fn start(&mut self, stack: &[String], name: &str, tag: &str) {
        match name {
            "model" => self.models.push(Item::default()),
            "layout" => self.layouts.push(Layout::default()),
            "variant" => {
                if let Some(layout) = self.layouts.last_mut() {
                    layout.variants.push(Item::default());
                }
            }
            "group" => self.groups.push(OptionGroup {
                multiple: !tag.contains("allowMultipleSelection=\"false\""),
                ..OptionGroup::default()
            }),
            "option" => {
                if let Some(group) = self.groups.last_mut() {
                    group.options.push(Item::default());
                }
            }
            _ => {}
        }
        let _ = stack;
    }

    /// Text of `<name>` or `<description>` inside a `<configItem>` goes to the item that
    /// is being read: the innermost model, variant, layout, option or group.
    fn text(&mut self, stack: &[String], text: &str) {
        let [.., config_item, field] = stack else {
            return;
        };
        if config_item != "configItem" || !matches!(field.as_str(), "name" | "description") {
            return;
        }
        let owner = stack.iter().rev().find(|e| {
            matches!(
                e.as_str(),
                "model" | "variant" | "layout" | "option" | "group"
            )
        });
        let item: Option<&mut Item> = match owner.map(String::as_str) {
            Some("model") => self.models.last_mut(),
            Some("variant") => self.layouts.last_mut().and_then(|l| l.variants.last_mut()),
            Some("layout") => self.layouts.last_mut().map(|l| &mut l.item),
            Some("option") => self.groups.last_mut().and_then(|g| g.options.last_mut()),
            Some("group") => self.groups.last_mut().map(|g| &mut g.item),
            _ => None,
        };
        if let Some(item) = item {
            if field == "name" {
                item.name = text.to_owned();
            } else {
                item.description = text.to_owned();
            }
        }
    }

    pub fn layout(&self, name: &str) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.item.name == name)
    }

    /// The description of a layout, or its name when the registry doesn't know it.
    pub fn layout_label(&self, name: &str) -> String {
        match self.layout(name) {
            Some(l) if !l.item.description.is_empty() => l.item.description.clone(),
            _ => name.to_owned(),
        }
    }

    /// The description of one variant of a layout, or its name when unknown.
    pub fn variant_label(&self, layout: &str, variant: &str) -> String {
        self.layout(layout)
            .and_then(|l| l.variants.iter().find(|v| v.name == variant))
            .map(|v| v.description.clone())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| variant.to_owned())
    }

    /// The group an option name (`caps:escape`) belongs to.
    pub fn group_of(&self, option: &str) -> Option<&OptionGroup> {
        self.groups
            .iter()
            .find(|g| g.options.iter().any(|o| o.name == option))
    }

    pub fn option_label(&self, option: &str) -> String {
        self.group_of(option)
            .and_then(|g| g.options.iter().find(|o| o.name == option))
            .map(|o| o.description.clone())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| option.to_owned())
    }
}

/// `&amp,`, `&lt,`, `&gt,`, `&quot,`, `&apos,` and numeric references.
fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else { break };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A config string like `us,br` or `grp:alt_shift_toggle,caps:escape` as its parts.
pub fn split_list(text: &str) -> Vec<String> {
    text.split(',').map(|p| p.trim().to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE xkbConfigRegistry SYSTEM "xkb.dtd">
<xkbConfigRegistry version="1.1">
  <modelList>
    <model><configItem><name>pc105</name><description>Generic 105-key PC</description><vendor>Generic</vendor></configItem></model>
  </modelList>
  <layoutList>
    <layout>
      <configItem>
        <name>br</name>
        <shortDescription>pt</shortDescription>
        <description>Portuguese (Brazil)</description>
        <languageList><iso639Id>por</iso639Id></languageList>
      </configItem>
      <variantList>
        <variant><configItem><name>abnt2</name><description>Portuguese (Brazil, ABNT2)</description></configItem></variant>
        <variant><configItem><name>nodeadkeys</name><description>Portuguese (Brazil, no dead keys)</description></configItem></variant>
      </variantList>
    </layout>
    <layout>
      <configItem><name>us</name><description>English (US)</description></configItem>
    </layout>
  </layoutList>
  <optionList>
    <!-- a comment with <tags> in it -->
    <group allowMultipleSelection="false">
      <configItem><name>caps</name><description>Caps Lock behavior</description></configItem>
      <option><configItem><name>caps:escape</name><description>Make Caps Lock an additional Esc</description></configItem></option>
      <option><configItem><name>caps:swapescape</name><description>Swap Esc &amp; Caps Lock</description></configItem></option>
    </group>
    <group allowMultipleSelection="true">
      <configItem><name>grp</name><description>Switching to another layout</description></configItem>
      <option><configItem><name>grp:alt_shift_toggle</name><description>Alt+Shift</description></configItem></option>
    </group>
  </optionList>
</xkbConfigRegistry>"#;

    #[test]
    fn reads_layouts_variants_models_and_options() {
        let r = Registry::parse(SAMPLE);
        assert_eq!(r.models.len(), 1);
        assert_eq!(r.models[0].name, "pc105");
        // sorted by what a person reads
        assert_eq!(r.layouts[0].item.name, "us");
        let br = r.layout("br").unwrap();
        assert_eq!(br.item.description, "Portuguese (Brazil)");
        assert_eq!(br.variants.len(), 2);
        assert_eq!(r.variant_label("br", "abnt2"), "Portuguese (Brazil, ABNT2)");
        assert_eq!(r.layout_label("zz"), "zz");
        assert_eq!(r.groups.len(), 2);
        assert!(!r.groups[0].multiple);
        assert!(r.groups[1].multiple);
        assert_eq!(r.group_of("caps:escape").unwrap().item.name, "caps");
        assert_eq!(r.option_label("caps:swapescape"), "Swap Esc & Caps Lock");
        assert_eq!(r.option_label("made:up"), "made:up");
    }

    #[test]
    fn splits_config_lists_keeping_empty_parts() {
        assert_eq!(split_list("us,br"), ["us", "br"]);
        assert_eq!(split_list(",abnt2"), ["", "abnt2"]);
    }

    #[test]
    fn reads_the_installed_registry_when_there_is_one() {
        if let Some(r) = Registry::load("evdev") {
            assert!(r.layout("us").is_some());
            assert!(!r.groups.is_empty());
            assert!(r
                .groups
                .iter()
                .any(|g| g.options.iter().any(|o| o.name.starts_with("grp:"))));
        }
    }
}
