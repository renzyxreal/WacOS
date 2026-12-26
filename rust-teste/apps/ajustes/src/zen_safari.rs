//! Optional macOS 27 Golden Gate Safari styling for Zen Browser (userChrome.css + userContent.css).
//! Source theme: https://github.com/Thien-Daniel/zen-safari-golden-gate (MIT).
//! Off by default; backs up pre-existing user CSS to `.wacos-bak` and restores it when turned off.

use std::path::{Path, PathBuf};

use serde_json::Value;

const MARKER: &str = "/* WacOS:zen-safari-golden-gate */";
const USER_CHROME: &str = include_str!("zen_safari/userChrome.css");
const USER_CONTENT: &str = include_str!("zen_safari/userContent.css");

fn zen_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("zen"))
}

fn resolver_perfil_ini(zen_root: &Path, ini: &str) -> Option<PathBuf> {
    let mut in_install = false;
    let mut in_profile = false;
    let mut current_path: Option<String> = None;
    let mut default1_path: Option<String> = None;
    let mut first_path: Option<String> = None;

    for raw in ini.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_install = line.starts_with("[Install");
            in_profile = line.starts_with("[Profile");
            if in_profile {
                current_path = None;
            }
            continue;
        }
        if in_install {
            if let Some(p) = line.strip_prefix("Default=") {
                let rel = p.trim().replace('/', "\\");
                if !rel.is_empty() {
                    return Some(zen_root.join(rel));
                }
            }
        } else if in_profile {
            if let Some(p) = line.strip_prefix("Path=") {
                let rel = p.trim().to_string();
                if first_path.is_none() && !rel.is_empty() {
                    first_path = Some(rel.clone());
                }
                current_path = Some(rel);
            } else if line == "Default=1" {
                if let Some(ref p) = current_path {
                    default1_path = Some(p.clone());
                }
            }
        }
    }

    default1_path
        .or(first_path)
        .map(|rel| zen_root.join(rel.replace('/', "\\")))
}

fn perfil_ativo() -> Option<PathBuf> {
    let root = zen_root()?;
    let ini = std::fs::read_to_string(root.join("profiles.ini")).ok()?;
    let prof = resolver_perfil_ini(&root, &ini)?;
    prof.is_dir().then_some(prof)
}

#[allow(dead_code)]
pub fn instalado() -> bool {
    perfil_ativo().is_some()
}

fn set_pref(content: &str, key: &str, raw_value: &str) -> String {
    let prefix = format!("user_pref(\"{key}\",");
    let new_line = format!("user_pref(\"{key}\", {raw_value});");
    let mut found = false;
    let mut out: Vec<String> = Vec::new();
    for line in content.lines() {
        if line.trim_start().starts_with(&prefix) {
            if !found {
                out.push(new_line.clone());
                found = true;
            }
        } else {
            out.push(line.to_string());
        }
    }
    if !found {
        out.push(new_line);
    }
    let mut joined = out.join("\r\n");
    if !joined.is_empty() {
        joined.push_str("\r\n");
    }
    joined
}

fn unescape_js_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Move `zen-toggle-compact-mode` from sidebar header to start of `nav-bar`
/// so WacOS's three traffic-light window buttons never overlap it.
fn mover_compact_para_navbar(content: &str) -> String {
    let prefix = "user_pref(\"browser.uiCustomization.state\", \"";
    let Some(start_idx) = content.find(prefix) else {
        return content.to_string();
    };
    let val_start = start_idx + prefix.len();
    let rest = &content[val_start..];
    let mut escaped = false;
    let mut end_rel = None;
    for (i, ch) in rest.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            end_rel = Some(i);
            break;
        }
    }
    let Some(end_rel) = end_rel else {
        return content.to_string();
    };
    let json_raw = unescape_js_string(&rest[..end_rel]);
    let Ok(mut root) = serde_json::from_str::<Value>(&json_raw) else {
        return content.to_string();
    };
    let Some(placements) = root.get_mut("placements").and_then(Value::as_object_mut) else {
        return content.to_string();
    };
    if let Some(arr) = placements
        .get_mut("zen-sidebar-top-buttons")
        .and_then(Value::as_array_mut)
    {
        arr.retain(|v| v.as_str() != Some("zen-toggle-compact-mode"));
    }
    if let Some(nav) = placements.get_mut("nav-bar").and_then(Value::as_array_mut) {
        nav.retain(|v| v.as_str() != Some("zen-toggle-compact-mode"));
        nav.insert(0, Value::String("zen-toggle-compact-mode".to_string()));
    }
    let Ok(updated_json) = serde_json::to_string(&root) else {
        return content.to_string();
    };
    let js_escaped = updated_json.replace('\\', "\\\\").replace('"', "\\\"");
    set_pref(content, "browser.uiCustomization.state", &format!("\"{js_escaped}\""))
}

fn write_managed_css(dst: &Path, body: &str) -> Result<(), String> {
    let bak = dst.with_extension("css.wacos-bak");
    if dst.is_file() && !bak.is_file() {
        let existing = std::fs::read_to_string(dst).unwrap_or_default();
        if !existing.starts_with(MARKER) {
            std::fs::copy(dst, &bak).map_err(|e| format!("backup {}: {e}", dst.display()))?;
        }
    }
    std::fs::write(dst, body).map_err(|e| format!("write {}: {e}", dst.display()))
}

fn restore_managed_css(dst: &Path) -> Result<(), String> {
    let bak = dst.with_extension("css.wacos-bak");
    if bak.is_file() {
        std::fs::rename(&bak, dst).map_err(|e| format!("restore {}: {e}", dst.display()))?;
    } else if dst.is_file() {
        let existing = std::fs::read_to_string(dst).unwrap_or_default();
        if existing.starts_with(MARKER) {
            std::fs::remove_file(dst).map_err(|e| format!("remove {}: {e}", dst.display()))?;
        }
    }
    Ok(())
}

pub fn aplicar_no_perfil(prof: &Path, ativar: bool, abas_horizontais: bool) -> Result<(), String> {
    let chrome = prof.join("chrome");
    let uc = chrome.join("userChrome.css");
    let uct = chrome.join("userContent.css");
    let prefs_path = prof.join("prefs.js");

    if ativar {
        std::fs::create_dir_all(&chrome).map_err(|e| format!("mkdir {}: {e}", chrome.display()))?;
        write_managed_css(&uc, USER_CHROME)?;
        write_managed_css(&uct, USER_CONTENT)?;

        let mut prefs = std::fs::read_to_string(&prefs_path).unwrap_or_default();
        prefs = set_pref(&prefs, "toolkit.legacyUserProfileCustomizations.stylesheets", "true");
        prefs = set_pref(&prefs, "zen.view.use-single-toolbar", "false");
        prefs = set_pref(&prefs, "zen.urlbar.behavior", "\"normal\"");
        prefs = set_pref(&prefs, "zen.urlbar.replace-newtab", "false");
        prefs = set_pref(&prefs, "uc.safari.horizontal-tabs", if abas_horizontais { "true" } else { "false" });
        prefs = set_pref(&prefs, "browser.newtabpage.activity-stream.showSearch", "false");
        prefs = set_pref(&prefs, "browser.newtabpage.activity-stream.feeds.topsites", "true");
        prefs = mover_compact_para_navbar(&prefs);
        std::fs::write(&prefs_path, prefs).map_err(|e| format!("write {}: {e}", prefs_path.display()))?;
    } else {
        restore_managed_css(&uc)?;
        restore_managed_css(&uct)?;
        if prefs_path.is_file() {
            let mut prefs = std::fs::read_to_string(&prefs_path).unwrap_or_default();
            prefs = set_pref(&prefs, "zen.view.use-single-toolbar", "true");
            prefs = set_pref(&prefs, "zen.urlbar.behavior", "\"floating-on-type\"");
            prefs = set_pref(&prefs, "zen.urlbar.replace-newtab", "true");
            prefs = set_pref(&prefs, "uc.safari.horizontal-tabs", "false");
            std::fs::write(&prefs_path, prefs).map_err(|e| format!("write {}: {e}", prefs_path.display()))?;
        }
    }
    Ok(())
}

pub fn aplicar(ativar: bool, abas_horizontais: bool) -> bool {
    let Some(prof) = perfil_ativo() else {
        return false;
    };
    aplicar_no_perfil(&prof, ativar, abas_horizontais).is_ok()
}

pub fn definir_abas_horizontais(horizontal: bool) -> bool {
    let Some(prof) = perfil_ativo() else {
        return false;
    };
    let prefs_path = prof.join("prefs.js");
    if !prefs_path.is_file() {
        return false;
    }
    let Ok(prefs) = std::fs::read_to_string(&prefs_path) else {
        return false;
    };
    let updated = set_pref(
        &prefs,
        "uc.safari.horizontal-tabs",
        if horizontal { "true" } else { "false" },
    );
    std::fs::write(&prefs_path, updated).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_install_profile_over_default1() {
        let root = Path::new("C:\\Zen");
        let ini = "[General]\nStartWithLastProfile=1\n\n\
                   [Profile0]\nName=Default (release)\nPath=Profiles/active.rel\n\n\
                   [InstallABC]\nDefault=Profiles/active.rel\nLocked=1\n\n\
                   [Profile1]\nName=Default Profile\nPath=Profiles/empty.def\nDefault=1\n";
        let resolved = resolver_perfil_ini(root, ini).unwrap();
        assert_eq!(resolved, PathBuf::from("C:\\Zen\\Profiles\\active.rel"));
    }

    #[test]
    fn apply_and_rollback_preserves_existing_user_css() {
        let tmp = std::env::temp_dir().join(format!("wacos-zen-safari-test-{}", std::process::id()));
        let chrome = tmp.join("chrome");
        std::fs::create_dir_all(&chrome).unwrap();
        let uc = chrome.join("userChrome.css");
        let original = "/* user custom css */\n#nav-bar { opacity: 0.9; }\n";
        std::fs::write(&uc, original).unwrap();
        let prefs_path = tmp.join("prefs.js");
        let initial_prefs = concat!(
            "user_pref(\"browser.uiCustomization.state\", \"{\\\"placements\\\":{\\\"nav-bar\\\":[\\\"back-button\\\"],\\\"zen-sidebar-top-buttons\\\":[\\\"zen-toggle-compact-mode\\\"]}}\");\r\n"
        );
        std::fs::write(&prefs_path, initial_prefs).unwrap();

        aplicar_no_perfil(&tmp, true, false).unwrap();
        assert!(std::fs::read_to_string(&uc).unwrap().starts_with(MARKER));
        let applied_prefs = std::fs::read_to_string(&prefs_path).unwrap();
        assert!(applied_prefs.contains("user_pref(\"zen.urlbar.behavior\", \"normal\");"));
        assert!(applied_prefs.contains("user_pref(\"uc.safari.horizontal-tabs\", false);"));
        assert!(applied_prefs.contains("[\\\"zen-toggle-compact-mode\\\",\\\"back-button\\\"]"));
        assert!(applied_prefs.contains("\\\"zen-sidebar-top-buttons\\\":[]"));

        aplicar_no_perfil(&tmp, false, false).unwrap();
        assert_eq!(std::fs::read_to_string(&uc).unwrap(), original);
        assert!(!chrome.join("userContent.css").exists());
        let reverted_prefs = std::fs::read_to_string(&prefs_path).unwrap();
        assert!(reverted_prefs.contains("user_pref(\"zen.view.use-single-toolbar\", true);"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
