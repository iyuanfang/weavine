use rusqlite::{params, Connection};

const SEVEN_DAYS_SECS: i64 = 7 * 86_400;

struct EndedEvent {
    id: String,
    user_id: String,
    title: String,
    end_at: String,
}

/// After 2026-08-27's archive-hook refactor (interaction.action +
/// business.event::update → create an Interaction on archived_at None → Some
/// transition), Interaction rows are NOT auto-written here anymore. This pass
/// survives only to bump Contact.last_interaction_at for ended-but-not-yet-
/// archived events so the keep-in-touch cadence keeps ticking; the Interaction
/// that ties the contact to the event is now created when the user archives the
/// event.
pub fn run(conn: &Connection, window_secs: i64) -> rusqlite::Result<usize> {
    let candidates = fetch_recently_ended_events(conn, window_secs)?;
    let mut touched = 0usize;
    for ev in &candidates {
        touched += touch_contacts_for_event(conn, ev)?;
    }
    Ok(touched)
}

fn fetch_recently_ended_events(conn: &Connection, window_secs: i64) -> rusqlite::Result<Vec<EndedEvent>> {
    let mut stmt = conn.prepare(
        "SELECT e.id, e.user_id, e.title, e.end_at \
         FROM \"Event\" e \
         WHERE e.archived_at IS NULL \
           AND e.end_at IS NOT NULL \
           AND julianday(e.end_at) >= julianday('now') - (?1 / 86400.0) \
           AND julianday(e.end_at) <  julianday('now') \
           AND EXISTS ( \
               SELECT 1 FROM EntityLink el \
               WHERE el.user_id = e.user_id \
                 AND el.from_type = 'event' \
                 AND el.from_id = e.id \
                 AND el.relation_type = 'participated' \
           ) \
         ORDER BY e.end_at ASC",
    )?;
    let rows = stmt.query_map(params![window_secs], |r| {
        Ok(EndedEvent {
            id: r.get(0)?,
            user_id: r.get(1)?,
            title: r.get(2)?,
            end_at: r.get(3)?,
        })
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

fn touch_contacts_for_event(conn: &Connection, ev: &EndedEvent) -> rusqlite::Result<usize> {
    let participants: Vec<String> = {
        let mut stmt = conn.prepare(
            "SELECT el.to_id FROM EntityLink el \
             WHERE el.user_id = ?1 \
               AND el.from_type = 'event' \
               AND el.from_id = ?2 \
               AND el.relation_type = 'participated'",
        )?;
        let rows = stmt.query_map(params![&ev.user_id, &ev.id], |r| r.get::<_, String>(0))?;
        rows.filter_map(|r| r.ok()).collect()
    };

    let mut touched = 0usize;
    let tx = conn.unchecked_transaction()?;
    for contact_id in &participants {
        let updated = tx.execute(
            "UPDATE Contact SET last_interaction_at = ?1 \
             WHERE id = ?2 AND user_id = ?3 \
               AND (last_interaction_at IS NULL OR last_interaction_at < ?1)",
            params![&ev.end_at, contact_id, &ev.user_id],
        )?;
        if updated > 0 {
            touched += 1;
        }
        if let Err(e) = crate::business::keep_in_touch::schedule_for_contact_tx(&tx, contact_id) {
            eprintln!(
                "[auto_log::touch_contacts] keep_in_touch re-schedule for {contact_id} failed: {e}"
            );
        }
    }
    tx.commit()?;
    Ok(touched)
}

pub fn run_with_default_window(conn: &Connection) -> rusqlite::Result<usize> {
    run(conn, SEVEN_DAYS_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn fresh_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::migration::run(&conn).unwrap();
        conn
    }

    fn make_user(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO \"User\" (id, name, email, created_at, updated_at) \
             VALUES (?1, ?1, ?1 || '@x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
            params![id],
        )
        .unwrap();
    }

    fn make_contact(conn: &Connection, id: &str, user_id: &str) {
        conn.execute(
            "INSERT INTO \"Contact\" (id, user_id, nickname, last_interaction_at, created_at, updated_at) \
             VALUES (?1, ?2, ?1, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z')",
            params![id, user_id],
        )
        .unwrap();
    }

    fn make_event(conn: &Connection, id: &str, user_id: &str, end_at: &str) {
        conn.execute(
            "INSERT INTO \"Event\" (id, user_id, title, event_type, start_at, end_at, created_at, updated_at) \
             VALUES (?1, ?2, 'meet', 'event', ?3, ?4, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
            params![id, user_id, end_at, end_at],
        )
        .unwrap();
    }

    fn add_participant(conn: &Connection, event_id: &str, user_id: &str, contact_id: &str) {
        conn.execute(
            "INSERT INTO EntityLink \
                (id, user_id, from_type, from_id, to_type, to_id, relation_type, role) \
             VALUES (?1, ?2, 'event', ?3, 'contact', ?4, 'participated', 'participant')",
            params![uuid::Uuid::new_v4().to_string(), user_id, event_id, contact_id],
        )
        .unwrap();
    }

    /// An event end timestamp inside the auto-log window.
    ///
    /// The window is relative to *now* (`julianday('now') - N days`), so a
    /// hard-coded date silently falls out of it as time passes - these tests
    /// used to pass only while "now" was close to 2026-08-20. Derive the
    /// timestamp from the clock instead.
    fn recent_end_at() -> String {
        (chrono::Utc::now() - chrono::Duration::hours(1))
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string()
    }
    #[test]
    fn does_not_write_interactions() {
        let conn = fresh_db();
        make_user(&conn, "u1");
        make_contact(&conn, "c1", "u1");
        make_contact(&conn, "c2", "u1");
        make_event(&conn, "e1", "u1", &recent_end_at());
        add_participant(&conn, "e1", "u1", "c1");
        add_participant(&conn, "e1", "u1", "c2");

        run(&conn, 7 * 86_400).unwrap();

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM Interaction", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "auto_log must not auto-create Interactions anymore");
    }

    #[test]
    fn idempotent_when_rerun() {
        let conn = fresh_db();
        make_user(&conn, "u1");
        make_contact(&conn, "c1", "u1");
        make_event(&conn, "e1", "u1", &recent_end_at());
        add_participant(&conn, "e1", "u1", "c1");

        assert_eq!(run(&conn, 7 * 86_400).unwrap(), 1);
        assert_eq!(run(&conn, 7 * 86_400).unwrap(), 0);
    }

    #[test]
    fn skips_archived_event() {
        let conn = fresh_db();
        make_user(&conn, "u1");
        make_contact(&conn, "c1", "u1");
        make_event(&conn, "e1", "u1", &recent_end_at());
        add_participant(&conn, "e1", "u1", "c1");
        conn.execute(
            "UPDATE \"Event\" SET archived_at = CURRENT_TIMESTAMP WHERE id = 'e1'",
            [],
        )
        .unwrap();

        assert_eq!(run(&conn, 7 * 86_400).unwrap(), 0);
    }

    #[test]
    fn skips_event_with_no_participants() {
        let conn = fresh_db();
        make_user(&conn, "u1");
        make_contact(&conn, "c1", "u1");
        make_event(&conn, "e1", "u1", &recent_end_at());

        assert_eq!(run(&conn, 7 * 86_400).unwrap(), 0);
    }

    #[test]
    fn skips_event_outside_window() {
        let conn = fresh_db();
        make_user(&conn, "u1");
        make_contact(&conn, "c1", "u1");
        make_event(&conn, "e1", "u1", "2026-01-01T10:00:00.000Z");
        add_participant(&conn, "e1", "u1", "c1");

        assert_eq!(run(&conn, 7 * 86_400).unwrap(), 0);
    }

    #[test]
    fn bumps_last_interaction_at() {
        let conn = fresh_db();
        make_user(&conn, "u1");
        make_contact(&conn, "c1", "u1");
        let end_at = recent_end_at();
        make_event(&conn, "e1", "u1", &end_at);
        add_participant(&conn, "e1", "u1", "c1");

        run(&conn, 7 * 86_400).unwrap();
        let last: String = conn
            .query_row(
                "SELECT last_interaction_at FROM Contact WHERE id = 'c1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(last, end_at);
    }
}