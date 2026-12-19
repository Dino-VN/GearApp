//! Extensible JSON-file-based localization system for GearApp.
//!
//! Built-in Vietnamese (`vi`, default) and English (`en`, fallback) locales are
//! embedded directly into the binary via `include_str!`. Any additional or
//! override `<code>.json` files placed inside the user's `locales/` directory
//! (next to `settings.json`) are automatically discovered at startup and when
//! calling [`reload`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use serde_json::Value;

pub const DEFAULT_LANG: &str = "vi";
pub const FALLBACK_LANG: &str = "en";

const BUILTIN_VI_JSON: &str = include_str!("../assets/locales/vi.json");
const BUILTIN_EN_JSON: &str = include_str!("../assets/locales/en.json");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleMeta {
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug)]
struct LocaleEntry {
    code: String,
    name: String,
    has_explicit_name: bool,
    strings: HashMap<String, String>,
}

#[derive(Debug)]
struct LocaleStore {
    locales: HashMap<String, LocaleEntry>,
}

static STORE: OnceLock<RwLock<Arc<LocaleStore>>> = OnceLock::new();
static STORE_GEN: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static LOCAL_STORE: RefCell<(u64, Option<Arc<LocaleStore>>)> = const { RefCell::new((0, None)) };
}

fn store() -> &'static RwLock<Arc<LocaleStore>> {
    STORE.get_or_init(|| RwLock::new(Arc::new(LocaleStore::load(locales_dir().as_deref()))))
}

fn with_store<R>(f: impl FnOnce(&LocaleStore) -> R) -> R {
    let generation = STORE_GEN.load(Ordering::Acquire);
    LOCAL_STORE.with_borrow_mut(|slot| {
        if slot.0 != generation || slot.1.is_none() {
            let arc = store().read().unwrap_or_else(|e| e.into_inner()).clone();
            *slot = (generation, Some(arc));
        }
        f(slot.1.as_deref().unwrap())
    })
}

/// Directory for user-supplied locale JSON files (`locales/` sibling of `settings.json`).
pub fn locales_dir() -> Option<PathBuf> {
    crate::settings::settings_path()?
        .parent()
        .map(|parent| parent.join("locales"))
}

/// Reload built-in locales and re-scan [`locales_dir`] for additions or overrides.
pub fn reload() {
    let fresh = Arc::new(LocaleStore::load(locales_dir().as_deref()));
    let mut guard = store().write().unwrap_or_else(|e| e.into_inner());
    *guard = fresh;
    STORE_GEN.fetch_add(1, Ordering::Release);
}

/// Return all available locales sorted with `vi` first, `en` second, and any
/// custom user locales alphabetically by code.
pub fn available_locales() -> Vec<LocaleMeta> {
    with_store(|s| s.available_locales())
}

/// Translate `key` for `lang`, falling back to `"en"` if missing, and finally
/// returning `key.to_string()` if undefined everywhere. Never panics.
pub fn tr(lang: &str, key: &str) -> String {
    with_store(|s| s.translate(lang, key))
}

/// Translate `key` for `lang` and substitute `{name}` placeholders from `args`.
pub fn tr_fmt(lang: &str, key: &str, args: &[(&str, &str)]) -> String {
    let template = tr(lang, key);
    format_template(&template, args)
}

impl LocaleStore {
    fn load_builtin_only() -> Self {
        let mut locales = HashMap::new();
        for (raw, fallback) in [(BUILTIN_VI_JSON, "vi"), (BUILTIN_EN_JSON, "en")] {
            if let Ok(entry) = parse_locale_json(raw, Some(fallback)) {
                locales.insert(entry.code.clone(), entry);
            }
        }
        Self { locales }
    }

    fn load(extra_dir: Option<&Path>) -> Self {
        let mut store = Self::load_builtin_only();
        if let Some(dir) = extra_dir {
            store.merge_dir(dir);
        }
        store
    }

    fn merge_dir(&mut self, dir: &Path) {
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };

        let mut paths: Vec<PathBuf> = read_dir
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            })
            .collect();
        paths.sort();

        for path in paths {
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let stem = path.file_stem().and_then(|s| s.to_str());
            let Ok(parsed) = parse_locale_json(&raw, stem) else {
                continue;
            };
            self.merge_entry(parsed);
        }
    }

    fn merge_entry(&mut self, incoming: LocaleEntry) {
        if let Some(existing) = self.locales.get_mut(&incoming.code) {
            if incoming.has_explicit_name {
                existing.name = incoming.name;
                existing.has_explicit_name = true;
            }
            existing.strings.extend(incoming.strings);
        } else {
            self.locales.insert(incoming.code.clone(), incoming);
        }
    }

    fn available_locales(&self) -> Vec<LocaleMeta> {
        let mut list: Vec<LocaleMeta> = self
            .locales
            .values()
            .map(|entry| LocaleMeta {
                code: entry.code.clone(),
                name: entry.name.clone(),
            })
            .collect();
        list.sort_by(|a, b| {
            let rank = |code: &str| match code {
                "vi" => 0u8,
                "en" => 1u8,
                _ => 2u8,
            };
            rank(&a.code)
                .cmp(&rank(&b.code))
                .then_with(|| a.code.cmp(&b.code))
        });
        list
    }

    fn translate(&self, lang: &str, key: &str) -> String {
        // Zero-allocation fast path for already-normalized codes ("vi", "en", etc.).
        if let Some(val) = self
            .locales
            .get(lang)
            .and_then(|entry| entry.strings.get(key))
        {
            return val.clone();
        }
        if lang != FALLBACK_LANG
            && self.locales.contains_key(lang)
            && let Some(val) = self
                .locales
                .get(FALLBACK_LANG)
                .and_then(|entry| entry.strings.get(key))
        {
            return val.clone();
        }

        let normalized = normalize_code(lang);

        if let Some(val) = self
            .locales
            .get(&normalized)
            .and_then(|entry| entry.strings.get(key))
        {
            return val.clone();
        }

        // If a regional tag like "vi-vn" or "zh-tw" was provided, try its base subtag.
        if let Some(base) = normalized.split(['-', '_']).next()
            && base != normalized
            && let Some(val) = self
                .locales
                .get(base)
                .and_then(|entry| entry.strings.get(key))
        {
            return val.clone();
        }

        if normalized != FALLBACK_LANG
            && let Some(val) = self
                .locales
                .get(FALLBACK_LANG)
                .and_then(|entry| entry.strings.get(key))
        {
            return val.clone();
        }

        key.to_string()
    }
}

fn normalize_code(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

fn parse_locale_json(raw: &str, fallback_code: Option<&str>) -> Result<LocaleEntry, String> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid locale JSON: {e}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "Locale JSON root must be an object".to_string())?;

    let code_from_json = obj
        .get("_code")
        .and_then(Value::as_str)
        .map(normalize_code)
        .filter(|s| !s.is_empty());

    let code = code_from_json
        .or_else(|| {
            fallback_code
                .map(normalize_code)
                .filter(|s| !s.is_empty())
        })
        .ok_or_else(|| "Locale JSON is missing `_code`".to_string())?;

    let explicit_name = obj
        .get("_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let (name, has_explicit_name) = match explicit_name {
        Some(n) => (n, true),
        None => (code.clone(), false),
    };

    let mut strings = HashMap::with_capacity(obj.len());
    for (k, v) in obj {
        if k.starts_with('_') {
            continue;
        }
        if let Some(s) = v.as_str() {
            strings.insert(k.clone(), s.to_string());
        }
    }

    Ok(LocaleEntry {
        code,
        name,
        has_explicit_name,
        strings,
    })
}

/// Single-pass `{placeholder}` substitution so replacement values containing
/// `{other}` are never re-expanded.
fn format_template(template: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() || !template.contains('{') {
        return template.to_string();
    }

    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('}') {
            let token = &after_open[..close];
            if let Some((_, value)) = args.iter().find(|(name, _)| *name == token) {
                out.push_str(value);
            } else {
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
            rest = &after_open[close + 1..];
        } else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn builtin_vi_and_en_parse_with_identical_key_sets() {
        let vi = parse_locale_json(BUILTIN_VI_JSON, Some("vi")).expect("vi.json should parse");
        let en = parse_locale_json(BUILTIN_EN_JSON, Some("en")).expect("en.json should parse");

        assert_eq!(vi.code, "vi");
        assert_eq!(vi.name, "Tiếng Việt");
        assert_eq!(en.code, "en");
        assert_eq!(en.name, "English");

        let vi_keys: BTreeSet<&str> = vi.strings.keys().map(String::as_str).collect();
        let en_keys: BTreeSet<&str> = en.strings.keys().map(String::as_str).collect();

        let missing_in_vi: Vec<&str> = en_keys.difference(&vi_keys).copied().collect();
        let missing_in_en: Vec<&str> = vi_keys.difference(&en_keys).copied().collect();

        assert!(
            missing_in_vi.is_empty(),
            "Keys missing in vi.json: {missing_in_vi:?}"
        );
        assert!(
            missing_in_en.is_empty(),
            "Keys missing in en.json: {missing_in_en:?}"
        );
        assert!(!vi_keys.is_empty());
    }

    #[test]
    fn default_settings_language_is_vi() {
        let settings = crate::settings::AppSettings::default();
        assert_eq!(settings.language, "vi");
    }

    #[test]
    fn fallback_to_en_and_placeholder_formatting_work() {
        let store = LocaleStore::load_builtin_only();

        // Built-in lookups
        assert_eq!(store.translate("vi", "nav.devices"), "Thiết bị");
        assert_eq!(store.translate("en", "nav.devices"), "Devices");

        // Unknown language falls back to English
        assert_eq!(store.translate("fr", "nav.settings"), "Settings");

        // Regional tag resolves to base language
        assert_eq!(store.translate("vi-VN", "nav.settings"), "Cài đặt");

        // Unknown key returns key itself without panicking
        assert_eq!(
            store.translate("vi", "nonexistent.translation.key"),
            "nonexistent.translation.key"
        );

        // Single-pass placeholder formatting
        let formatted = format_template(
            &store.translate("en", "perf.stage_profile_meta"),
            &[("stage", "2"), ("profile", "1")],
        );
        assert_eq!(formatted, "Stage 2 · Profile 1");

        // Replacement values containing braces are not re-expanded
        let safe = format_template("{a} {b}", &[("a", "{b}"), ("b", "ok")]);
        assert_eq!(safe, "{b} ok");

        // Public API smoke test
        assert_eq!(
            tr_fmt("vi", "overview.profile_n", &[("n", "3")]),
            "Hồ sơ 3"
        );
    }

    #[test]
    fn custom_locales_and_overrides_from_directory() {
        let dir = std::env::temp_dir().join(format!("gearapp-i18n-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // Add brand-new Japanese locale (partial — should fall back to English for missing keys)
        fs::write(
            dir.join("ja.json"),
            r#"{"_code": "ja", "_name": "日本語", "nav.devices": "デバイス"}"#,
        )
        .unwrap();

        // Override a single key in built-in Vietnamese without losing other keys or _name
        fs::write(
            dir.join("vi.json"),
            r#"{"_code": "vi", "nav.devices": "Chuột của tôi"}"#,
        )
        .unwrap();

        // Add another custom locale to verify alphabetical ordering after vi & en
        fs::write(
            dir.join("de.json"),
            r#"{"_name": "Deutsch", "nav.devices": "Geräte"}"#,
        )
        .unwrap();

        let store = LocaleStore::load(Some(&dir));
        let metas = store.available_locales();
        let codes: Vec<&str> = metas.iter().map(|m| m.code.as_str()).collect();
        assert_eq!(codes, vec!["vi", "en", "de", "ja"]);
        assert_eq!(metas[0].name, "Tiếng Việt");

        // Override took effect while untouched keys remain
        assert_eq!(store.translate("vi", "nav.devices"), "Chuột của tôi");
        assert_eq!(store.translate("vi", "nav.settings"), "Cài đặt");

        // Custom locale translates present keys and falls back to English for missing keys
        assert_eq!(store.translate("ja", "nav.devices"), "デバイス");
        assert_eq!(store.translate("ja", "nav.settings"), "Settings");
        assert_eq!(store.translate("de", "nav.devices"), "Geräte");

        let _ = fs::remove_dir_all(&dir);
    }
}
