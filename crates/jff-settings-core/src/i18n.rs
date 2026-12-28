//! The texts in the user's language. They are written in English in the code, and `po/` has the
//! translations, which are built into the program.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Languages with a translation, by the start of the locale's name.
const CATALOGS: &[(&str, &str)] = &[("pt", include_str!("../../../po/pt_BR.po"))];

static TEXTS: OnceLock<HashMap<String, String>> = OnceLock::new();

/// Picks the language of the system. Without this call every text stays in English.
///
/// The session's own variables come first, then `/etc/locale.conf`: a session that was started
/// without them still gets the language of the system. Call it before GTK starts, which reads
/// the same variables.
pub fn init() {
    let mut locale = locale(|name| std::env::var(name).ok());
    if locale.is_none() {
        let conf = std::fs::read_to_string("/etc/locale.conf").unwrap_or_default();
        locale = system_locale(&conf);
        if let Some(found) = &locale {
            std::env::set_var("LANG", found);
        }
    }
    let language = std::env::var("LANGUAGE").unwrap_or_default();
    if let Some(po) = catalog(&locale.unwrap_or_default(), &language) {
        let _ = TEXTS.set(parse(po));
    }
}

fn locale(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(var)
        .find(|value| !value.is_empty())
}

/// The locale set in the text of `/etc/locale.conf`.
fn system_locale(conf: &str) -> Option<String> {
    let value = |name: &str| {
        conf.lines()
            .filter_map(|line| line.trim().split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.trim_matches(['"', '\'']).to_owned())
    };
    locale(value)
}

/// `language` is a list of languages by preference, which the C locale turns off.
fn catalog(locale: &str, language: &str) -> Option<&'static str> {
    let name = locale.split(['.', '@']).next().unwrap_or_default();
    if matches!(name, "" | "C" | "POSIX") {
        return None;
    }
    for wanted in language.split(':').filter(|l| !l.is_empty()).chain([name]) {
        let code = wanted.split(['_', '.', '@']).next().unwrap_or_default();
        if code == "en" {
            return None;
        }
        if let Some((_, po)) = CATALOGS.iter().find(|(known, _)| *known == code) {
            return Some(po);
        }
    }
    None
}

/// `text` in the user's language, as it is when there is no translation.
pub fn tr(text: &str) -> &str {
    TEXTS
        .get()
        .and_then(|texts| texts.get(text))
        .map_or(text, String::as_str)
}

/// `text` with its `{name}`s filled in. Values are not looked at again, so they can hold braces.
pub fn fill(text: &str, values: &[(&str, String)]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let found = after.split_once('}').and_then(|(name, tail)| {
            let (_, value) = values.iter().find(|(known, _)| *known == name)?;
            Some((value, tail))
        });
        match found {
            Some((value, tail)) => {
                out.push_str(value);
                rest = tail;
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A translated text with values in it: `trf!("Delete {name}?", name = name)`.
#[macro_export]
macro_rules! trf {
    ($text:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::fill(
            $crate::i18n::tr($text),
            &[$((stringify!($name), $value.to_string())),+],
        )
    };
}

/// The translations of a `.po` file. The header, and what is not translated, are left out.
pub fn parse(po: &str) -> HashMap<String, String> {
    let mut texts = HashMap::new();
    let (mut id, mut text) = (String::new(), String::new());
    let mut in_text = false;
    let mut keep = |id: &mut String, text: &mut String| {
        let (id, text) = (std::mem::take(id), std::mem::take(text));
        if !id.is_empty() && !text.is_empty() {
            texts.insert(id, text);
        }
    };
    for line in po.lines().map(str::trim) {
        let quoted = if let Some(rest) = line.strip_prefix("msgid ") {
            keep(&mut id, &mut text);
            in_text = false;
            rest
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            in_text = true;
            rest
        } else if line.starts_with('"') {
            line
        } else {
            continue;
        };
        let piece = unquote(quoted);
        if in_text { &mut text } else { &mut id }.push_str(&piece);
    }
    keep(&mut id, &mut text);
    texts
}

fn unquote(quoted: &str) -> String {
    let inner = quoted
        .strip_prefix('"')
        .and_then(|q| q.strip_suffix('"'))
        .unwrap_or_default();
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_follows_the_locale() {
        let portuguese = |locale, language| catalog(locale, language).is_some();
        assert!(portuguese("pt_BR.UTF-8", ""));
        assert!(portuguese("pt_PT", ""));
        assert!(portuguese("en_US.UTF-8", "pt_BR:en"));
        assert!(!portuguese("pt_BR.UTF-8", "en_US:pt_BR"));
        assert!(portuguese("pt_BR.UTF-8", "xx:pt"));
        assert!(!portuguese("en_US.UTF-8", ""));
        assert!(!portuguese("C.UTF-8", "pt_BR"));
        assert!(!portuguese("", ""));
        assert!(!portuguese("ptx_BR", ""));
    }

    #[test]
    fn the_first_variable_that_is_set_wins() {
        let var = |name: &str| match name {
            "LC_ALL" => Some(String::new()),
            "LC_MESSAGES" => Some("pt_BR.UTF-8".to_owned()),
            _ => Some("en_US.UTF-8".to_owned()),
        };
        assert_eq!(locale(var).as_deref(), Some("pt_BR.UTF-8"));
        assert_eq!(locale(|_| None), None);
    }

    #[test]
    fn the_system_locale_is_read() {
        let conf = "# system\nLANG=\"pt_BR.UTF-8\"\nLC_TIME=en_GB.UTF-8\n";
        assert_eq!(system_locale(conf).as_deref(), Some("pt_BR.UTF-8"));
        assert_eq!(system_locale(""), None);
    }

    #[test]
    fn values_go_in_once() {
        let values = [("a", "{b}".to_owned()), ("b", "2".to_owned())];
        assert_eq!(fill("{b}: {a} {c} {", &values), "2: {b} {c} {");
    }

    #[test]
    fn po_files_are_read() {
        let po = "msgid \"\"\nmsgstr \"\"\n\"Language: pt\\n\"\n\n\
                  # a note\nmsgid \"One \"\n\"\\\"two\\\"\"\nmsgstr \"Um\\n\"\n\"dois\"\n\n\
                  msgid \"Left\"\nmsgstr \"\"\n";
        let texts = parse(po);
        assert_eq!(texts.len(), 1);
        assert_eq!(texts["One \"two\""], "Um\ndois");
    }

    #[test]
    fn without_a_language_texts_stay() {
        assert_eq!(tr("Displays"), "Displays");
        assert_eq!(trf!("Delete {name}?", name = "DP-1"), "Delete DP-1?");
    }
}
