//! v5 themes: shipped light/dark + imported CSS (spec `v5-skills-themes-squads.md`). An imported
//! theme is trusted UI code, so the validator is a strict allowlist, not a blocklist: no at-rules,
//! no remote urls, no HTML, no duplicate core tokens, and a real contrast floor.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const MAX_THEMES: usize = 50;
pub const MAX_CSS: usize = 100 << 10;
pub const SHIPPED: &[&str] = &["system", "light", "dark"];

#[derive(serde::Serialize, Clone, Debug)]
pub struct Theme { pub slug: String, pub name: String, pub contrast: f64 }

pub fn dir(data: &Path) -> PathBuf { data.join("themes") }

pub fn slugify(name: &str) -> Result<String, String> {
    let s: String = name.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|x| !x.is_empty()).collect::<Vec<_>>().join("-");
    if s.len() < 2 || s.len() > 32 { return Err("a theme name needs at least two letters or digits".into()) }
    if SHIPPED.contains(&s.as_str()) { return Err("that name belongs to a built-in theme".into()) }
    Ok(s)
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(j) => rest = &rest[i + 2 + j + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

fn hex(s: &str) -> Option<(f64, f64, f64)> {
    let h = s.trim();
    let h = h.strip_prefix('#')?;
    let full = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => h.to_string(),
        _ => return None,
    };
    let (r, g, b) = (
        u8::from_str_radix(&full[0..2], 16).ok()?,
        u8::from_str_radix(&full[2..4], 16).ok()?,
        u8::from_str_radix(&full[4..6], 16).ok()?,
    );
    Some((r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0))
}

fn lum((r, g, b): (f64, f64, f64)) -> f64 {
    let f = |x: f64| if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
}

pub fn contrast(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Returns the contrast ratio of the two core tokens, or the reason the CSS is refused.
pub fn validate(css: &str) -> Result<f64, String> {
    if css.len() > MAX_CSS { return Err("the theme is larger than 100 KB".into()) }
    let clean = strip_comments(css);
    if clean.contains('<') { return Err("a theme is CSS only".into()) }
    if clean.contains('@') { return Err("at-rules (@import, @media, @font-face) are not allowed in a theme".into()) }
    let lower = clean.to_lowercase();
    if lower.contains("url(") || lower.contains("image-set(") { return Err("remote or embedded urls are not allowed in a theme".into()) }
    if !lower.contains(":root") && !lower.contains("html") { return Err("the theme must set its tokens on :root or html".into()) }
    let decl = |name: &str| -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut rest = clean.as_str();
        while let Some(i) = rest.find(name) {
            let before_ok = rest[..i].chars().next_back().is_none_or(|c| c.is_whitespace() || c == '{' || c == ';');
            let after = rest[i + name.len()..].trim_start();
            if before_ok {
                if let Some(v) = after.strip_prefix(':') {
                    out.push(v.split([';', '}']).next().unwrap_or("").trim().to_string());
                }
            }
            rest = &rest[i + name.len()..];
        }
        out
    };
    let mut vals: std::collections::HashMap<&str, String> = Default::default();
    let bgs = decl("--background");
    let fgs = decl("--foreground");
    if bgs.len() != 1 { return Err(if bgs.is_empty() { "the theme must define --background".into() } else { "--background is declared twice".into() }) }
    if fgs.len() != 1 { return Err(if fgs.is_empty() { "the theme must define --foreground".into() } else { "--foreground is declared twice".into() }) }
    vals.insert("bg", bgs[0].clone());
    vals.insert("fg", fgs[0].clone());
    for (token, key) in [("--needs", "needs"), ("--bad", "bad"), ("--ok", "ok")] {
        if let Some(v) = decl(token).last() { vals.insert(key, v.clone()); }
    }
    let bg = hex(vals.get("bg").ok_or("the theme must define --background")?).ok_or("--background must be #rgb or #rrggbb")?;
    let fg = hex(vals.get("fg").ok_or("the theme must define --foreground")?).ok_or("--foreground must be #rgb or #rrggbb")?;
    let ratio = contrast(bg, fg);
    if ratio < 4.5 { return Err(format!("--foreground on --background is {ratio:.1}:1; it must be at least 4.5:1")) }
    for k in ["needs", "bad", "ok"] {
        if let Some(v) = vals.get(k) {
            if let Some(c) = hex(v) {
                if contrast(bg, c) < 3.0 { return Err(format!("--{k} is too close to the background; it must be at least 3:1")) }
            }
        }
    }
    Ok(ratio)
}

pub fn list(data: &Path) -> Vec<Theme> {
    let mut out: Vec<Theme> = SHIPPED.iter().map(|s| Theme { slug: s.to_string(), name: match *s { "system" => "System".into(), "light" => "Light".into(), _ => "Dark".into() }, contrast: 0.0 }).collect();
    let mut imported: Vec<Theme> = std::fs::read_dir(dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let slug = name.strip_suffix(".json")?;
            if !crate::issues::valid_slug(slug) { return None }
            let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
            Some(Theme { slug: slug.to_string(), name: v["name"].as_str().unwrap_or(slug).to_string(), contrast: v["contrast"].as_f64().unwrap_or(0.0) })
        })
        .collect();
    imported.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.extend(imported);
    out
}

pub fn create(data: &Path, name: &str, css: &str) -> Result<Theme, String> {
    let slug = slugify(name)?;
    let ratio = validate(css)?;
    let d = dir(data);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    if d.join(format!("{slug}.css")).exists() { return Err("that theme name is taken".into()) }
    if list(data).iter().filter(|t| !SHIPPED.contains(&t.slug.as_str())).count() >= MAX_THEMES { return Err(format!("at most {MAX_THEMES} themes")) }
    let tmp = d.join(format!(".{slug}.css.tmp"));
    std::fs::write(&tmp, css).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o600));
    std::fs::rename(&tmp, d.join(format!("{slug}.css"))).map_err(|e| e.to_string())?;
    std::fs::write(d.join(format!("{slug}.json")), json!({"name": name.trim(), "contrast": ratio}).to_string()).map_err(|e| e.to_string())?;
    Ok(Theme { slug, name: name.trim().to_string(), contrast: ratio })
}

pub fn delete(data: &Path, slug: &str) -> Result<(), String> {
    if !crate::issues::valid_slug(slug) || SHIPPED.contains(&slug) { return Err("not a theme you can delete".into()) }
    let d = dir(data);
    let _ = std::fs::remove_file(d.join(format!("{slug}.css")));
    std::fs::remove_file(d.join(format!("{slug}.json"))).map_err(|_| "no such theme".to_string())
}

/// The file the browser links, after a real path check.
pub fn css_path(data: &Path, slug: &str) -> Option<PathBuf> {
    if !crate::issues::valid_slug(slug) || SHIPPED.contains(&slug) { return None }
    let base = std::fs::canonicalize(dir(data)).ok()?;
    let p = std::fs::canonicalize(dir(data).join(format!("{slug}.css"))).ok()?;
    if !p.starts_with(&base) || !p.is_file() { return None }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_math_and_token_checks() {
        assert!((contrast(hex("#000").unwrap(), hex("#fff").unwrap()) - 21.0).abs() < 0.1);
        assert!((contrast(hex("#000").unwrap(), hex("#000").unwrap()) - 1.0).abs() < 0.01);
        assert!(contrast(hex("#abc").unwrap(), hex("#000").unwrap()) > 8.0);
        let good = ":root { --background: #000; --foreground: #fff; }";
        assert!(validate(good).is_ok());
        assert!(validate(":root { --background: #fff; --foreground: #fafafa; }").unwrap_err().contains("4.5"));
        assert!(validate(":root { --background: #000; --foreground: #fff; } @IMPORT 'x';").unwrap_err().contains("at-rules"));
        assert!(validate(":root { --background: #000; --foreground: #fff; background: url(//evil/x); }").is_err());
        assert!(validate(":root { --background:#000; --background:#fff; --foreground:#000; }").unwrap_err().contains("twice"));
        assert!(validate(".x { --background:#000; --foreground:#fff; }").unwrap_err().contains(":root"));
        assert!(validate(":root { --background:#000; --foreground:#fff; } <script>").is_err());
    }

    #[test]
    fn themes_are_created_served_and_deleted() {
        let base = std::env::temp_dir().join(format!("posd-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert!(slugify("Ocean Blue").as_deref() == Ok("ocean-blue"));
        assert!(slugify("Light").is_err(), "a built-in name is reserved");
        let t = create(&base, "Ocean Blue", ":root { --background: #001122; --foreground: #ffffff; }").unwrap();
        assert_eq!(t.slug, "ocean-blue");
        assert!(list(&base).iter().any(|x| x.slug == "ocean-blue"));
        assert!(css_path(&base, "ocean-blue").is_some());
        assert!(css_path(&base, "../themes/ocean-blue").is_none());
        assert!(create(&base, "Ocean Blue", ":root { --background:#000; --foreground:#fff; }").is_err(), "a taken name");
        assert!(delete(&base, "system").is_err());
        delete(&base, "ocean-blue").unwrap();
        assert!(list(&base).iter().all(|x| x.slug != "ocean-blue"));
        assert!(delete(&base, "..").is_err());
        std::fs::remove_dir_all(&base).ok();
    }
}
