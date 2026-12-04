//! v5 saved views: a name, a validated issue filter and a layout (spec `v5-board-views-labels.md`).
//! The stored query is data; every use rebuilds bound parameters through `issues::IssueFilter`.
use crate::issues::IssueFilter;
use rusqlite::{Connection, params};

pub const MAX_VIEWS: i64 = 100;

#[derive(serde::Serialize, Clone, Debug)]
pub struct View {
    pub id: i64,
    pub name: String,
    pub query: serde_json::Value,
    pub mode: String,
    pub position: i64,
}

fn mode_ok(mode: &str) -> Result<String, String> {
    match mode.trim() {
        "list" | "board" => Ok(mode.trim().to_string()),
        _ => Err("mode must be list or board".into()),
    }
}

fn name_ok(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 40 || n.chars().any(|c| c.is_control() || crate::labels::is_cf(c)) {
        return Err("a view name is 1 to 40 characters".into());
    }
    Ok(n.to_string())
}

fn row(c: &Connection, r: &rusqlite::Row) -> rusqlite::Result<View> {
    let raw: String = r.get(2)?;
    let stored: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::json!({}));
    // A deleted label or agent drops that filter; the view stays usable.
    let query = IssueFilter::sanitize(c, &stored).to_json();
    Ok(View { id: r.get(0)?, name: r.get(1)?, query, mode: r.get(3)?, position: r.get(4)? })
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<View>> {
    let mut st = c.prepare("SELECT id,name,query,mode,position FROM views ORDER BY position, id LIMIT ?1")?;
    st.query_map([MAX_VIEWS], |r| row(c, r))?.collect()
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<View>> {
    let mut st = c.prepare("SELECT id,name,query,mode,position FROM views WHERE id=?1")?;
    let mut it = st.query_map([id], |r| row(c, r))?;
    it.next().transpose()
}

pub fn create(c: &Connection, name: &str, query: &serde_json::Value, mode: &str, position: Option<i64>) -> Result<i64, String> {
    let name = name_ok(name)?;
    let mode = mode_ok(mode)?;
    let f = IssueFilter::from_json(query)?;
    let n: i64 = c.query_row("SELECT count(*) FROM views", [], |r| r.get(0)).unwrap_or(0);
    if n >= MAX_VIEWS {
        return Err(format!("at most {MAX_VIEWS} views"));
    }
    c.execute(
        "INSERT INTO views(name,query,mode,position,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?5)",
        params![name, serde_json::to_string(&f.to_json()).unwrap(), mode, position.unwrap_or(0).clamp(0, 10_000), crate::db::now()],
    )
    .map_err(|e| e.to_string())?;
    Ok(c.last_insert_rowid())
}

pub fn update(c: &Connection, id: i64, name: Option<&str>, query: Option<&serde_json::Value>, mode: Option<&str>, position: Option<i64>) -> Result<(), String> {
    let cur = get(c, id).map_err(|e| e.to_string())?.ok_or("no such view")?;
    let name = match name {
        Some(n) => name_ok(n)?,
        None => cur.name,
    };
    let mode = match mode {
        Some(m) => mode_ok(m)?,
        None => cur.mode,
    };
    let raw = match query {
        Some(q) => {
            let f = IssueFilter::from_json(q)?;
            serde_json::to_string(&f.to_json()).unwrap()
        }
        None => serde_json::to_string(&cur.query).unwrap(),
    };
    c.execute(
        "UPDATE views SET name=?1, query=?2, mode=?3, position=?4, updated_at=?5 WHERE id=?6",
        params![name, raw, mode, position.unwrap_or(cur.position).clamp(0, 10_000), crate::db::now(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete(c: &Connection, id: i64) -> Result<(), String> {
    c.execute("DELETE FROM views WHERE id=?1", [id]).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_validate_and_drop_a_deleted_label() {
        let c = crate::db::mem();
        assert!(IssueFilter::from_json(&serde_json::json!({"bogus": 1})).is_err());
        assert!(create(&c, "Mine", &serde_json::json!({"status":"todo"}), "board", None).is_ok());
        let label = crate::labels::create(&c, "Ops", Some("green")).unwrap();
        let id = create(&c, "Tagged", &serde_json::json!({"label": label}), "list", Some(2)).unwrap();
        assert_eq!(get(&c, id).unwrap().unwrap().query, serde_json::json!({"label": label}));
        crate::labels::delete(&c, label).unwrap();
        let v = get(&c, id).unwrap().unwrap();
        assert_eq!(v.query, serde_json::json!({}), "a deleted label is dropped, not an error");
        assert_eq!(v.position, 2);
        assert!(update(&c, id, Some("Renamed"), None, Some("board"), None).is_ok());
        assert_eq!(get(&c, id).unwrap().unwrap().name, "Renamed");
        delete(&c, id).unwrap();
        assert!(get(&c, id).unwrap().is_none());
    }
}
