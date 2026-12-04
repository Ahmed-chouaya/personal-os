//! v5 skills: create, import, toggle and delete (spec `v5-skills-themes-squads.md`). A skill is
//! model instructions, never data to execute blindly: an import lands disabled, a named skill is
//! never silently skipped, and every path parameter is a validated slug.
use serde_json::{Value, json};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const MAX_SKILLS: usize = 200;
pub const MAX_FILES: usize = 100;
pub const MAX_BYTES: u64 = 2 << 20;
pub const MAX_DEPTH: usize = 8;
pub const MAX_TITLE: usize = 120;

#[derive(serde::Serialize, Clone, Debug)]
pub struct Skill {
    pub slug: String,
    pub title: String,
    pub note: String,
    pub enabled: bool,
    pub licence: String,
    pub files: u64,
    pub size: u64,
}

pub fn dir(data: &Path) -> PathBuf { data.join("skills") }

fn valid(slug: &str) -> Result<(), String> {
    if crate::issues::valid_slug(slug) {
        Ok(())
    } else {
        Err("a skill slug is 2 to 32 lowercase letters, digits and dashes".into())
    }
}

/// The first `name:` of YAML-ish frontmatter, else the first `# ` line, else the slug.
fn title_of(text: &str, slug: &str) -> String {
    let mut lines = text.lines();
    if lines.clone().next().is_some_and(|l| l.trim() == "---") {
        for l in lines.by_ref().skip(1) {
            if l.trim() == "---" { break }
            if let Some(v) = l.trim().strip_prefix("name:") {
                let t = v.trim().trim_matches('"').trim_matches('\'');
                if !t.is_empty() { return cap(t) }
            }
        }
    }
    for l in text.lines() {
        if let Some(v) = l.trim().strip_prefix("# ") {
            if !v.trim().is_empty() { return cap(v.trim()) }
        }
    }
    slug.to_string()
}

fn cap(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && !crate::labels::is_cf(*c)).take(MAX_TITLE).collect::<String>().trim().to_string()
}

/// The directory scan both the UI and studio use: a real directory (never a symlink) with a manifest.
pub fn read(data: &Path, slug: &str) -> Option<Skill> {
    if valid(slug).is_err() { return None }
    let d = dir(data).join(slug);
    let md = std::fs::symlink_metadata(&d).ok()?;
    if !md.file_type().is_dir() { return None }
    let meta: Value = serde_json::from_str(&std::fs::read_to_string(d.join(".pos-skill.json")).ok()?).ok()?;
    let text = std::fs::read_to_string(d.join("SKILL.md")).unwrap_or_default();
    let (files, size) = measure(&d).unwrap_or((0, 0));
    Some(Skill {
        slug: slug.to_string(),
        title: title_of(&text, slug),
        note: cap(meta["note"].as_str().unwrap_or("")),
        enabled: meta["enabled"] == true,
        licence: meta["licence"].as_str().unwrap_or("").to_string(),
        files,
        size,
    })
}

pub fn list(data: &Path) -> Vec<Skill> {
    let mut out: Vec<Skill> = std::fs::read_dir(dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read(data, &e.file_name().to_string_lossy()))
        .collect();
    out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    out
}

pub fn enabled(data: &Path, slug: &str) -> bool {
    read(data, slug).is_some_and(|s| s.enabled)
}

fn measure(d: &Path) -> std::io::Result<(u64, u64)> {
    let mut files = 0;
    let mut size = 0;
    let mut stack = vec![d.to_path_buf()];
    while let Some(p) = stack.pop() {
        for e in std::fs::read_dir(&p)?.flatten() {
            let md = e.metadata()?;
            if md.file_type().is_symlink() { continue }
            if md.is_dir() { stack.push(e.path()) } else if md.is_file() { files += 1; size += md.len() }
            if files > 10_000 { return Ok((files, size)) }
        }
    }
    Ok((files, size))
}

fn manifest(data: &Path, slug: &str) -> Result<Value, String> {
    let p = dir(data).join(slug).join(".pos-skill.json");
    let md = std::fs::symlink_metadata(&p).map_err(|_| "no such skill".to_string())?;
    if !md.is_file() || md.file_type().is_symlink() {
        return Err("the skill manifest is not a regular file".into());
    }
    serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?).map_err(|_| "the skill manifest is not valid JSON".to_string())
}

/// Writes the manifest atomically, keeping every key it had (provenance included).
fn write_manifest(d: &Path, v: &Value) -> Result<(), String> {
    let tmp = d.join(".pos-skill.json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, d.join(".pos-skill.json")).map_err(|e| e.to_string())
}

pub fn set_enabled(data: &Path, slug: &str, on: bool) -> Result<(), String> {
    valid(slug)?;
    let mut v = manifest(data, slug)?;
    let obj = v.as_object_mut().ok_or("the skill manifest is not an object")?;
    obj.insert("enabled".into(), json!(on));
    write_manifest(&dir(data).join(slug), &v)
}

pub fn create(data: &Path, slug: &str, name: &str, description: &str, instructions: &str) -> Result<(), String> {
    valid(slug)?;
    let name = cap(name.trim());
    let description = cap(description.trim());
    if name.is_empty() || name.chars().count() > 80 { return Err("the skill name is 1 to 80 characters".into()) }
    if description.chars().count() > 500 { return Err("the description is too long".into()) }
    if instructions.chars().count() > 20_000 { return Err("the instructions are too long".into()) }
    if list(data).len() >= MAX_SKILLS { return Err(format!("at most {MAX_SKILLS} skills")) }
    let d = dir(data).join(slug);
    if d.exists() { return Err("that skill slug is taken".into()) }
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let body = format!("---\nname: {name}\ndescription: {description}\n---\n\n{}\n", instructions.trim());
    std::fs::write(d.join("SKILL.md"), body).map_err(|e| e.to_string())?;
    write_manifest(&d, &json!({"enabled": true, "licence": "", "note": description}))?;
    let _ = std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    Ok(())
}

fn protected(path: &Path, data: &Path) -> bool {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let data = std::fs::canonicalize(data).unwrap_or_else(|_| data.to_path_buf());
    let guards = [data.clone(), home.join(".ssh"), home.join(".claude"), home.join(".composio"), home.join(".local/share/opencode")];
    guards.iter().any(|g| canon.starts_with(g) || g.starts_with(&canon))
}

/// Copies a folder into a temp skill dir, bounded, then renames. The source's manifest is never
/// copied: an import always lands disabled.
pub fn import(data: &Path, source: &Path, slug: &str) -> Result<(), String> {
    valid(slug)?;
    let src = std::fs::canonicalize(source).map_err(|_| format!("no such folder: {}", source.display()))?;
    if !src.is_dir() { return Err(format!("not a folder: {}", src.display())) }
    if protected(&src, data) { return Err("that folder is the data folder or a secrets folder; import a skill folder, not your data".into()) }
    if !src.join("SKILL.md").is_file() { return Err("the folder has no SKILL.md".into()) }
    if read(data, slug).is_some() { return Err("that skill slug is taken".into()) }
    if list(data).len() >= MAX_SKILLS { return Err(format!("at most {MAX_SKILLS} skills")) }
    let dest = dir(data).join(slug);
    if dest.exists() { return Err("that skill slug is taken".into()) }
    let tmp = dir(data).join(format!(".tmp-{slug}"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let result = copy_bounded(&src, &tmp, &src, 0, &mut (0u64, 0u64));
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let desc = std::fs::read_to_string(tmp.join("SKILL.md")).ok().map(|t| {
        t.lines().find_map(|l| l.trim().strip_prefix("description:").map(|v| cap(v.trim().trim_matches('"')))).unwrap_or_default()
    }).unwrap_or_default();
    // Our manifest, never the source's: disabled until the author turns it on.
    write_manifest(&tmp, &json!({"enabled": false, "licence": "", "note": desc}))?;
    std::fs::rename(&tmp, &dest).map_err(|e| { let _ = std::fs::remove_dir_all(&tmp); e.to_string() })?;
    let _ = std::fs::set_permissions(&dest, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    Ok(())
}

fn copy_bounded(src: &Path, dst: &Path, root: &Path, depth: usize, budget: &mut (u64, u64)) -> Result<(), String> {
    if depth > MAX_DEPTH { return Err("the folder is nested too deeply".into()) }
    for e in std::fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name();
        if name == ".git" || name == "node_modules" { continue }
        let from = e.path();
        let md = e.metadata().map_err(|x| x.to_string())?;
        if md.file_type().is_symlink() { continue }
        if md.is_dir() {
            let d = dst.join(&name);
            std::fs::create_dir_all(&d).map_err(|x| x.to_string())?;
            let _ = std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o700));
            copy_bounded(&from, &d, root, depth + 1, budget)?;
        } else if md.is_file() {
            if md.nlink() > 1 { return Err("the folder contains a hard link".into()) }
            budget.0 += 1;
            budget.1 += md.len();
            if budget.0 > MAX_FILES as u64 { return Err(format!("at most {MAX_FILES} files")) }
            if budget.1 > MAX_BYTES { return Err(format!("at most {} MB", MAX_BYTES >> 20)) }
            let out = dst.join(&name);
            let mut reader = std::fs::File::open(&from).map_err(|x| x.to_string())?;
            let mut writer = std::fs::File::create(&out).map_err(|x| x.to_string())?;
            let left = MAX_BYTES.saturating_sub(budget.1) + md.len();
            std::io::copy(&mut reader.take(left.min(md.len() + 1)), &mut writer).map_err(|x| x.to_string())?;
            let _ = std::fs::set_permissions(&out, std::os::unix::fs::PermissionsExt::from_mode(0o600));
        }
        let _ = root;
    }
    Ok(())
}

pub fn delete(data: &Path, slug: &str) -> Result<(), String> {
    valid(slug)?;
    let d = dir(data).join(slug);
    let md = std::fs::symlink_metadata(&d).map_err(|_| "no such skill".to_string())?;
    if !md.is_dir() || md.file_type().is_symlink() { return Err("that skill is not a real folder".into()) }
    std::fs::remove_dir_all(&d).map_err(|e| e.to_string())
}

pub fn named_by_agent(c: &rusqlite::Connection, slug: &str) -> Result<Option<String>, String> {
    for a in crate::db::agents(c).map_err(|e| e.to_string())? {
        let skills: Vec<String> = serde_json::from_str(&a.skills).unwrap_or_default();
        if skills.iter().any(|s| s == slug) { return Ok(Some(a.name)) }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn root(tag: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("posd-skill-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("data")).unwrap();
        std::fs::create_dir_all(base.join("src")).unwrap();
        (base.join("data"), base)
    }

    #[test]
    fn create_frontmatter_toggle_and_delete() {
        let (d, base) = root("create");
        create(&d, "ship-it", "Ship it", "How to ship", "Step one.").unwrap();
        let s = read(&d, "ship-it").unwrap();
        assert_eq!((s.title.as_str(), s.enabled), ("Ship it", true));
        let raw = std::fs::read_to_string(dir(&d).join("ship-it/SKILL.md")).unwrap();
        assert!(raw.starts_with("---\nname: Ship it\ndescription: How to ship\n---"), "{raw}");
        std::fs::write(dir(&d).join("ship-it/.pos-skill.json"), "{\"enabled\":true,\"licence\":\"MIT\",\"note\":\"n\",\"source\":\"x\"}").unwrap();
        set_enabled(&d, "ship-it", false).unwrap();
        let m: Value = serde_json::from_str(&std::fs::read_to_string(dir(&d).join("ship-it/.pos-skill.json")).unwrap()).unwrap();
        assert_eq!((m["enabled"].as_bool(), m["licence"].as_str(), m["source"].as_str()), (Some(false), Some("MIT"), Some("x")), "every key is kept");
        delete(&d, "ship-it").unwrap();
        assert!(read(&d, "ship-it").is_none());
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn import_skips_links_lands_disabled_and_refuses_the_data_folder() {
        let (d, base) = root("import");
        let src = base.join("src");
        std::fs::create_dir_all(src.join("nested")).unwrap();
        std::fs::write(src.join("SKILL.md"), "---\nname: Imported\ndescription: From a folder\n---\n\nDo it.\n").unwrap();
        std::fs::write(src.join("nested/a.txt"), "a").unwrap();
        std::fs::write(src.join(".pos-skill.json"), "{\"enabled\":true}").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", src.join("leak")).unwrap();
        import(&d, &src, "imported").unwrap();
        assert!(!dir(&d).join("imported/leak").exists(), "a symlink is skipped");
        assert_eq!(read(&d, "imported").unwrap().enabled, false, "an import lands disabled");
        let m: Value = serde_json::from_str(&std::fs::read_to_string(dir(&d).join("imported/.pos-skill.json")).unwrap()).unwrap();
        assert_eq!(m["note"], "From a folder");
        assert!(import(&d, &dir(&d), "self").unwrap_err().contains("data folder"));
        assert!(delete(&d, "..").is_err());
        assert!(delete(&d, "../skills").is_err());
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_hard_link_is_refused() {
        let (d, base) = root("hard");
        let src = base.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("SKILL.md"), "# H\n").unwrap();
        std::fs::hard_link(src.join("SKILL.md"), src.join("copy.md")).unwrap();
        let e = import(&d, &src, "hard").unwrap_err();
        assert!(e.contains("hard link"), "{e}");
        assert!(!dir(&d).join("hard").exists(), "no half-written skill");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_traversal_slug_is_refused_everywhere() {
        let (d, base) = root("slug");
        for s in ["..", "../x", "a/b", "A", "x", "a.b"] {
            assert!(set_enabled(&d, s, false).is_err(), "{s}");
            assert!(delete(&d, s).is_err(), "{s}");
            assert!(import(&d, &d, s).is_err(), "{s}");
        }
        std::fs::remove_dir_all(&base).ok();
    }
}
