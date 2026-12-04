//! v5 labels: named, coloured tags on issues (spec `v5-board-views-labels.md`). Local text only.
use rusqlite::{Connection, params};
use std::collections::HashMap;

pub const COLORS: &[&str] = &["gray", "red", "orange", "yellow", "green", "blue", "purple", "pink"];
pub const MAX_LABELS: i64 = 500;

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct Label {
    pub id: i64,
    pub name: String,
    pub color: String,
}

/// Control and formatting characters (Cc/Cf): a name must not smuggle a NUL, a bidi override or a
/// zero-width joiner. Full homoglyph folding is out of scope and documented.
pub fn is_cf(ch: char) -> bool {
    matches!(ch as u32,
        0x00AD | 0x061C | 0x06DD | 0x070F | 0x08E2 | 0x180E | 0xFEFF |
        0x0600..=0x0605 | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 |
        0x2066..=0x206F | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD |
        0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

fn bad(ch: char) -> bool {
    ch.is_control() || is_cf(ch)
}

/// The uniqueness key: trimmed, lowercased, formatting characters gone, whitespace collapsed.
pub fn name_key(name: &str) -> String {
    name.chars().filter(|c| !is_cf(*c)).collect::<String>().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn valid_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 32 || n.chars().any(bad) {
        return Err("a label name is 1 to 32 characters without control or zero-width characters".into());
    }
    Ok(n.to_string())
}

pub fn valid_color(color: &str) -> Result<String, String> {
    let c = color.trim();
    if COLORS.contains(&c) {
        Ok(c.to_string())
    } else {
        Err("unknown label colour".into())
    }
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Label> {
    Ok(Label { id: r.get(0)?, name: r.get(1)?, color: r.get(2)? })
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<(Label, i64)>> {
    let mut st = c.prepare(
        "SELECT l.id,l.name,l.color,
                (SELECT count(*) FROM issue_labels il JOIN issues i ON i.id=il.issue_id
                  WHERE il.label_id=l.id AND i.status NOT IN ('done','cancelled'))
         FROM labels l ORDER BY l.name COLLATE NOCASE, l.id LIMIT ?1",
    )?;
    st.query_map([MAX_LABELS], |r| Ok((row(r)?, r.get(3)?)))?.collect()
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<Label>> {
    let mut st = c.prepare("SELECT id,name,color FROM labels WHERE id=?1")?;
    let mut it = st.query_map([id], row)?;
    it.next().transpose()
}

pub fn create(c: &Connection, name: &str, color: Option<&str>) -> Result<i64, String> {
    let name = valid_name(name)?;
    let key = name_key(&name);
    let color = valid_color(color.unwrap_or("gray"))?;
    let n: i64 = c.query_row("SELECT count(*) FROM labels", [], |r| r.get(0)).unwrap_or(0);
    if n >= MAX_LABELS {
        return Err(format!("at most {MAX_LABELS} labels"));
    }
    c.execute(
        "INSERT INTO labels(name,name_key,color,created_at) VALUES(?1,?2,?3,?4)",
        params![name, key, color, crate::db::now()],
    )
    .map_err(|e| if e.to_string().contains("UNIQUE") { "that label name is taken".to_string() } else { e.to_string() })?;
    Ok(c.last_insert_rowid())
}

pub fn update(c: &Connection, id: i64, name: Option<&str>, color: Option<&str>) -> Result<(), String> {
    let cur = get(c, id).map_err(|e| e.to_string())?.ok_or("no such label")?;
    let name = match name {
        Some(n) => valid_name(n)?,
        None => cur.name,
    };
    let color = match color {
        Some(x) => valid_color(x)?,
        None => cur.color,
    };
    c.execute(
        "UPDATE labels SET name=?1, name_key=?2, color=?3 WHERE id=?4",
        params![name, name_key(&name), color, id],
    )
    .map_err(|e| if e.to_string().contains("UNIQUE") { "that label name is taken".to_string() } else { e.to_string() })?;
    Ok(())
}

pub fn delete(c: &Connection, id: i64) -> Result<(), String> {
    crate::db::tx(c, |c| {
        c.execute("DELETE FROM issue_labels WHERE label_id=?1", [id]).map_err(|e| e.to_string())?;
        c.execute("DELETE FROM labels WHERE id=?1", [id]).map_err(|e| e.to_string())?;
        Ok(())
    })
}

/// Deduped, capped and every id must exist. Returns the canonical list for linking.
pub fn validate_ids(c: &Connection, ids: &[i64]) -> Result<Vec<i64>, String> {
    let mut out: Vec<i64> = vec![];
    for id in ids {
        if !out.contains(id) {
            out.push(*id);
        }
    }
    if out.len() > crate::issues::MAX_LABELS_PER_ISSUE {
        return Err(format!("at most {} labels per issue", crate::issues::MAX_LABELS_PER_ISSUE));
    }
    for id in &out {
        if *id < 1 || get(c, *id).map_err(|e| e.to_string())?.is_none() {
            return Err(format!("no such label: {id}"));
        }
    }
    Ok(out)
}

/// Replaces an issue's labels. The caller wraps this and the issue update in one `db::tx`.
pub fn set_for_issue(c: &Connection, issue_id: i64, ids: &[i64]) -> Result<(), String> {
    c.execute("DELETE FROM issue_labels WHERE issue_id=?1", [issue_id]).map_err(|e| e.to_string())?;
    for id in ids {
        c.execute("INSERT OR IGNORE INTO issue_labels(issue_id,label_id) VALUES(?1,?2)", params![issue_id, id]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn for_issue(c: &Connection, issue_id: i64) -> rusqlite::Result<Vec<Label>> {
    let mut st = c.prepare(
        "SELECT l.id,l.name,l.color FROM labels l JOIN issue_labels il ON il.label_id=l.id
         WHERE il.issue_id=?1 ORDER BY l.name COLLATE NOCASE, l.id",
    )?;
    st.query_map([issue_id], row)?.collect()
}

/// One batched query for a page of issues (no N+1).
pub fn for_issues(c: &Connection, ids: &[i64]) -> rusqlite::Result<HashMap<i64, Vec<Label>>> {
    let mut out: HashMap<i64, Vec<Label>> = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let marks = (0..ids.len()).map(|i| format!("?{}", i + 1)).collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT il.issue_id,l.id,l.name,l.color FROM issue_labels il JOIN labels l ON l.id=il.label_id
         WHERE il.issue_id IN ({marks}) ORDER BY l.name COLLATE NOCASE, l.id"
    );
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map(rusqlite::params_from_iter(ids.iter().copied()), |r| {
        Ok((r.get::<_, i64>(0)?, Label { id: r.get(1)?, name: r.get(2)?, color: r.get(3)? }))
    })?;
    for row in rows {
        let (issue, label) = row?;
        out.entry(issue).or_default().push(label);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fold_and_reject_hidden_characters() {
        assert_eq!(name_key("  Marketing \t Team "), "marketing team");
        assert_eq!(name_key("É"), name_key("é"), "Unicode lowercase folds accents' case");
        assert_eq!(name_key("a\u{200b}b"), "ab", "zero-width space is not part of the key");
        assert!(valid_name("  ").is_err());
        assert!(valid_name("a\u{0}b").is_err(), "NUL is refused");
        assert!(valid_name("x\u{202e}y").is_err(), "a bidi override is refused");
        assert!(valid_name(&"x".repeat(33)).is_err());
        assert!(valid_color("red").is_ok() && valid_color("red; background:url(x)").is_err());
    }

    #[test]
    fn labels_are_unique_folded_and_detach_on_delete() {
        let c = crate::db::mem();
        let id = create(&c, "Marketing", Some("blue")).unwrap();
        assert!(create(&c, "marketing", None).unwrap_err().contains("taken"));
        assert_eq!(for_issue(&c, 1).unwrap().len(), 0);
        c.execute("INSERT INTO issues(title,created_at,updated_at) VALUES('x',1,1)", []).unwrap();
        let issue = c.last_insert_rowid();
        set_for_issue(&c, issue, &[id]).unwrap();
        assert_eq!(for_issue(&c, issue).unwrap()[0].name, "Marketing");
        delete(&c, id).unwrap();
        assert_eq!(for_issue(&c, issue).unwrap().len(), 0, "the link is gone");
        let list = list(&c).unwrap();
        assert!(list.is_empty());
    }
}
