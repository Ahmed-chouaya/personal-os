//! v5 squads: named groups of agents (spec `v5-skills-themes-squads.md`). A squad is a label for
//! the Team page; it never changes what an agent may do.
use rusqlite::{Connection, params};

#[derive(serde::Serialize, Clone, Debug)]
pub struct Squad { pub id: i64, pub name: String, pub description: String, pub agents: i64 }

pub fn name_ok(name: &str) -> Result<(String, String), String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 40 || n.chars().any(|c| c.is_control() || crate::labels::is_cf(c)) {
        return Err("a squad name is 1 to 40 characters".into());
    }
    Ok((n.to_string(), crate::labels::name_key(n)))
}

pub fn valid_description(d: &str) -> Result<String, String> {
    if d.chars().count() > 500 || d.chars().any(|c| c.is_control()) { return Err("the description is too long".into()) }
    Ok(d.trim().to_string())
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<Squad>> {
    let mut st = c.prepare(
        "SELECT s.id,s.name,s.description,(SELECT count(*) FROM agents a WHERE a.squad_id=s.id)
         FROM squads s ORDER BY s.name COLLATE NOCASE, s.id",
    )?;
    st.query_map([], |r| Ok(Squad { id: r.get(0)?, name: r.get(1)?, description: r.get(2)?, agents: r.get(3)? }))?.collect()
}

pub fn create(c: &Connection, name: &str, description: &str) -> Result<i64, String> {
    let (name, key) = name_ok(name)?;
    let description = valid_description(description)?;
    c.execute(
        "INSERT INTO squads(name,name_key,description,created_at,updated_at) VALUES(?1,?2,?3,?4,?4)",
        params![name, key, description, crate::db::now()],
    )
    .map_err(|e| if e.to_string().contains("UNIQUE") { "that squad name is taken".to_string() } else { e.to_string() })?;
    Ok(c.last_insert_rowid())
}

pub fn update(c: &Connection, id: i64, name: Option<&str>, description: Option<&str>) -> Result<(), String> {
    let cur: (String, String) = c.query_row("SELECT name,description FROM squads WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|_| "no such squad".to_string())?;
    let (name, key) = match name { Some(n) => name_ok(n)?, None => (cur.0, String::new()) };
    let key = if key.is_empty() { crate::labels::name_key(&name) } else { key };
    let description = match description { Some(d) => valid_description(d)?, None => cur.1 };
    c.execute(
        "UPDATE squads SET name=?1, name_key=?2, description=?3, updated_at=?4 WHERE id=?5",
        params![name, key, description, crate::db::now(), id],
    )
    .map_err(|e| if e.to_string().contains("UNIQUE") { "that squad name is taken".to_string() } else { e.to_string() })?;
    Ok(())
}

/// Agents keep existing; their squad link is cleared in the same savepoint.
pub fn delete(c: &Connection, id: i64) -> Result<(), String> {
    crate::db::tx(c, |c| {
        c.execute("UPDATE agents SET squad_id=NULL, updated_at=?1 WHERE squad_id=?2", params![crate::db::now(), id]).map_err(|e| e.to_string())?;
        c.execute("DELETE FROM squads WHERE id=?1", [id]).map_err(|e| e.to_string())?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squads_are_folded_unique_and_delete_clears_agents() {
        let c = crate::db::mem();
        let id = create(&c, "Engineering", "Builds things").unwrap();
        assert!(create(&c, "engineering", "").unwrap_err().contains("taken"));
        c.execute("INSERT INTO agents(slug,name,profile,skills,created_at,updated_at) VALUES('a','A','none','[]',1,1)", []).unwrap();
        let a = c.last_insert_rowid();
        c.execute("UPDATE agents SET squad_id=?1 WHERE id=?2", params![id, a]).unwrap();
        assert_eq!(list(&c).unwrap()[0].agents, 1);
        delete(&c, id).unwrap();
        let squad: Option<i64> = c.query_row("SELECT squad_id FROM agents WHERE id=?1", [a], |r| r.get(0)).unwrap();
        assert_eq!(squad, None, "the agent survives with no squad");
        assert!(list(&c).unwrap().is_empty());
        assert!(create(&c, "  ", "").is_err());
        assert!(create(&c, &"x".repeat(41), "").is_err());
    }
}
