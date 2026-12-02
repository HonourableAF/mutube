//! Load system fallback fonts (Bengali, Hindi, Arabic, CJK, ...) so non-Latin titles aren't boxes.

use std::process::Command;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut seen: Vec<String> = Vec::new();

    // Prefer a nicer UI font / mono font if the system has one (silently skipped otherwise).
    let norm = |s: &str| s.to_lowercase().replace([' ', '-'], "");
    let pick = |families: &[&str]| -> Option<(String, Vec<u8>)> {
        for f in families {
            let out = Command::new("fc-match").args(["-f", "%{family}|%{file}", f]).output().ok()?;
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            let (fam, file) = text.split_once('|')?;
            let file = file.trim();
            if norm(fam).contains(&norm(f)) && (file.ends_with(".ttf") || file.ends_with(".otf")) {
                if let Ok(bytes) = std::fs::read(file) {
                    return Some((f.to_string(), bytes));
                }
            }
        }
        None
    };
    if let Some((name, bytes)) = pick(&["Inter", "IBM Plex Sans", "Geist"]) {
        let key = format!("ui-{name}");
        fonts.font_data.insert(key.clone(), std::sync::Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, key);
    }
    if let Some((name, bytes)) = pick(&["JetBrains Mono", "IBM Plex Mono", "Fira Code"]) {
        let key = format!("mono-{name}");
        fonts.font_data.insert(key.clone(), std::sync::Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, key);
    }

    for lang in ["bn", "hi", "ta", "te", "ar", "he", "th", "ja", "ko", "zh-cn", "ru", "el"] {
        let Ok(out) = Command::new("fc-match").args(["-f", "%{file}", &format!(":lang={lang}")]).output() else {
            return; // no fontconfig: keep egui defaults
        };
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if path.is_empty() || seen.contains(&path) {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&path) {
            let name = format!("fallback-{}", seen.len());
            fonts.font_data.insert(name.clone(), std::sync::Arc::new(FontData::from_owned(bytes)));
            for fam in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.clone());
            }
            seen.push(path);
        }
    }
    ctx.set_fonts(fonts);
}
