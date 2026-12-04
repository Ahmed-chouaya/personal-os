//! v5 members: a local roster for the Team page. Personal OS has no accounts; a member grants
//! nothing and never enters an agent brief.
use rusqlite::{Connection, params};

#[derive(serde::Serialize, Clone, Debug)]
pub struct Member { pub id: i64, pub name: String, pub role: String, pub email: String, pub notes: String }

fn bad(s: &str) -> bool { s.chars().any(|c| c.is_control() || crate::labels::is_cf(c)) }

pub fn fields(name: &str, role: &str, email: &str, notes: &str) -> Result<(String, String, String, String), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || bad(name) { return Err("a member name is 1 to 80 characters".into()) }
    if role.chars().count() > 80 || bad(role) { return Err("the role is too long".into()) }
    if notes.chars().count() > 2_000 || bad(notes) { return Err("the notes are too long".into()) }
    let email = email.trim();
    if !email.is_empty() {
        // Shape only; the address is rendered as text, so it can never become a javascript: link.
        let ok = email.chars().count() <= 120 && email.split('@').count() == 2 && email.split('@').nth(1).is_some_and(|d| d.contains('.') && !d.starts_with('.') && !d.ends_with('.'));
        if !ok || email.chars().any(|c| c.is_whitespace() || "<>\"'".contains(c)) { return Err("that email address does not look right".into()) }
    }
    Ok((name.to_string(), role.trim().to_string(), email.to_string(), notes.trim().to_string()))
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<Member>> {
    let mut st = c.prepare("SELECT id,name,role,email,notes FROM members ORDER BY name COLLATE NOCASE, id")?;
    st.query_map([], |r| Ok(Member { id: r.get(0)?, name: r.get(1)?, role: r.get(2)?, email: r.get(3)?, notes: r.get(4)? }))?.collect()
}

pub fn create(c: &Connection, name: &str, role: &str, email: &str, notes: &str) -> Result<i64, String> {
    let (name, role, email, notes) = fields(name, role, email, notes)?;
    c.execute(
        "INSERT INTO members(name,role,email,notes,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?5)",
        params![name, role, email, notes, crate::db::now()],
    )
    .map_err(|e| e.to_string())?;
    Ok(c.last_insert_rowid())
}

pub fn update(c: &Connection, id: i64, name: Option<&str>, role: Option<&str>, email: Option<&str>, notes: Option<&str>) -> Result<(), String> {
    let cur: (String, String, String, String) = c.query_row("SELECT name,role,email,notes FROM members WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(|_| "no such member".to_string())?;
    let (name, role, email, notes) = fields(name.unwrap_or(&cur.0), role.unwrap_or(&cur.1), email.unwrap_or(&cur.2), notes.unwrap_or(&cur.3))?;
    c.execute(
        "UPDATE members SET name=?1, role=?2, email=?3, notes=?4, updated_at=?5 WHERE id=?6",
        params![name, role, email, notes, crate::db::now(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete(c: &Connection, id: i64) -> Result<(), String> {
    c.execute("DELETE FROM members WHERE id=?1", [id]).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn members_are_a_roster_with_shape_only_email() {
        let c = crate::db::mem();
        let id = create(&c, "Ada", "Engineer", "ada@example.com", "Likes compilers").unwrap();
        assert_eq!(list(&c).unwrap()[0].name, "Ada");
        assert!(create(&c, "Bob", "", "javascript:alert(1)", "").is_err());
        assert!(create(&c, "Bob", "", "not-an-email", "").is_err());
        assert!(create(&c, "", "", "", "").is_err());
        update(&c, id, None, Some("Founder"), None, None).unwrap();
        assert_eq!(list(&c).unwrap()[0].role, "Founder");
        delete(&c, id).unwrap();
        assert!(list(&c).unwrap().is_empty());
    }
}
