//! The journal rule: whether a change committed after an interaction was
//! accepted makes it invalid (`sdk/BOT-CONTRACT.md`, section 4, *Mechanism*).
//!
//! An interaction records the highest sequence number of `RealtimeChanges` at
//! acceptance. It is invalid once a later row
//!
//! - names its server and is of the kind `role`, `base-role` or `channel`;
//! - names its server and is of the kind `member`, or `access`, and either is
//!   about the invoker (`Subject` is the invoker's account) or about nobody in
//!   particular (an `access` row of a role's or section's override has no
//!   subject): somebody else joining, leaving or getting a role, or an override
//!   of another member's own, takes nothing from the invoker;
//! - is of the kind `user` and names the invoker's account (the account was
//!   disabled, held for security recovery, changed its session version or was
//!   deleted).
//!
//! A message written in private rests on the invoker's membership alone, so
//! there only the `member` and `user` rows about them count.
//!
//! `session`, `instance` and `policy` rows never count, nor does a kind this
//! module does not know.
//!
//! The reply's commit, the watcher and the timer at expiry each ask this in the
//! transaction that ends the interaction; the first to run settles the row.

use rusqlite::{Connection, params};

use super::interactions::{Interaction, Trigger};
use crate::values::Id;

/// Whether a row after `after` makes an interaction of `invoker` on `server`
/// invalid.
pub fn invalidated(db: &Connection, after: i64, server: Id, invoker: Id) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM RealtimeChanges
             WHERE Seq > ?1 AND (
                 (ServerId = ?2 AND (
                     Kind IN ('role', 'base-role', 'channel')
                     OR (Kind IN ('member', 'access') AND (Subject IS NULL OR Subject = ?3))))
                 OR (Kind = 'user' AND Subject = ?3)))",
        params![after, server, invoker],
        |row| row.get(0),
    )
}

/// The same for a message written in private.
fn invalidated_in_private(db: &Connection, after: i64, server: Id, invoker: Id) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM RealtimeChanges
             WHERE Seq > ?1 AND Subject = ?3 AND (Kind = 'user' OR (Kind = 'member' AND ServerId = ?2)))",
        params![after, server, invoker],
        |row| row.get(0),
    )
}

/// Whether a row since its acceptance makes a stored interaction invalid.
pub fn invalidates(db: &Connection, row: &Interaction) -> rusqlite::Result<bool> {
    let asked = if row.trigger == Trigger::Direct { invalidated_in_private } else { invalidated };
    asked(db, row.journal_seq, row.server, row.invoker)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE RealtimeChanges (
                Seq INTEGER PRIMARY KEY AUTOINCREMENT, Kind TEXT NOT NULL, Subject TEXT, ServerId TEXT,
                Origin TEXT, At INTEGER NOT NULL DEFAULT 0);",
        )
        .unwrap();
        db
    }

    fn write(db: &Connection, kind: &str, subject: Option<Id>, server: Option<Id>) {
        db.execute(
            "INSERT INTO RealtimeChanges (Kind, Subject, ServerId) VALUES (?1, ?2, ?3)",
            params![kind, subject, server],
        )
        .unwrap();
    }

    struct Scene {
        db: Connection,
        server: Id,
        invoker: Id,
        other: Id,
        elsewhere: Id,
        mark: i64,
    }

    /// A journal with something in it before the acceptance.
    fn scene() -> Scene {
        let db = journal();
        let (server, invoker, other, elsewhere) = (Id::random(), Id::random(), Id::random(), Id::random());
        write(&db, "role", Some(Id::random()), Some(server));
        write(&db, "member", Some(invoker), Some(server));
        let mark = db.query_row("SELECT MAX(Seq) FROM RealtimeChanges", [], |row| row.get(0)).unwrap();
        Scene { db, server, invoker, other, elsewhere, mark }
    }

    impl Scene {
        fn invalid(&self) -> bool {
            invalidated(&self.db, self.mark, self.server, self.invoker).unwrap()
        }
    }

    #[test]
    fn nothing_after_the_mark_leaves_the_interaction_valid() {
        let s = scene();
        assert!(!s.invalid(), "what came before the acceptance does not count");
    }

    #[test]
    fn a_role_a_base_role_a_channel_or_an_override_of_a_role_on_the_server_invalidate() {
        for (kind, subject) in [
            ("role", Some(Id::random())),
            ("base-role", Some(Id::random())),
            ("channel", Some(Id::random())),
            ("access", None),
        ] {
            let s = scene();
            write(&s.db, kind, subject, Some(s.server));
            assert!(s.invalid(), "{kind}");
        }
    }

    #[test]
    fn a_row_of_another_server_does_not_count() {
        for (kind, subject) in [("role", Some(Id::random())), ("base-role", None), ("channel", Some(Id::random())), ("access", None)] {
            let s = scene();
            write(&s.db, kind, subject, Some(s.elsewhere));
            assert!(!s.invalid(), "{kind}");
        }
    }

    #[test]
    fn a_member_row_counts_only_when_the_member_is_the_invoker() {
        let s = scene();
        write(&s.db, "member", Some(s.other), Some(s.server));
        assert!(!s.invalid(), "somebody else joined, left or got a role");
        write(&s.db, "member", Some(s.invoker), Some(s.elsewhere));
        assert!(!s.invalid(), "the invoker, on another server");
        write(&s.db, "member", Some(s.invoker), Some(s.server));
        assert!(s.invalid());
    }

    #[test]
    fn an_access_row_of_a_members_own_override_counts_only_for_the_invoker() {
        let s = scene();
        write(&s.db, "access", Some(s.other), Some(s.server));
        assert!(!s.invalid(), "another member's own override");
        write(&s.db, "access", Some(s.invoker), Some(s.server));
        assert!(s.invalid());
    }

    #[test]
    fn a_user_row_counts_when_it_names_the_invoker_whatever_its_server() {
        let s = scene();
        write(&s.db, "user", Some(s.other), None);
        assert!(!s.invalid(), "somebody else's account");
        write(&s.db, "user", Some(s.invoker), None);
        assert!(s.invalid());
        let s = scene();
        write(&s.db, "user", Some(s.invoker), Some(s.elsewhere));
        assert!(s.invalid());
    }

    #[test]
    fn in_private_only_the_invokers_own_membership_and_account_count() {
        let private = |s: &Scene| invalidated_in_private(&s.db, s.mark, s.server, s.invoker).unwrap();
        let s = scene();
        assert!(!private(&s), "what came before the acceptance does not count");
        for (kind, subject) in [
            ("role", Some(Id::random())),
            ("base-role", Some(Id::random())),
            ("channel", Some(Id::random())),
            ("access", None),
            ("access", Some(s.invoker)),
            ("member", Some(s.other)),
        ] {
            write(&s.db, kind, subject, Some(s.server));
            assert!(!private(&s), "{kind}");
        }
        write(&s.db, "member", Some(s.invoker), Some(s.elsewhere));
        assert!(!private(&s), "another server");
        write(&s.db, "member", Some(s.invoker), Some(s.server));
        assert!(private(&s));
        let s = scene();
        write(&s.db, "user", Some(s.invoker), None);
        assert!(private(&s));
    }

    #[test]
    fn session_instance_and_policy_rows_and_unknown_kinds_never_count() {
        for kind in ["session", "instance", "policy", "something-new"] {
            let s = scene();
            write(&s.db, kind, Some(s.invoker), Some(s.server));
            write(&s.db, kind, None, Some(s.server));
            assert!(!s.invalid(), "{kind}");
        }
    }

    #[test]
    fn only_rows_after_the_mark_are_read() {
        let s = scene();
        write(&s.db, "channel", Some(Id::random()), Some(s.server));
        let later = s.db.query_row("SELECT MAX(Seq) FROM RealtimeChanges", [], |row| row.get(0)).unwrap();
        assert!(invalidated(&s.db, s.mark, s.server, s.invoker).unwrap());
        assert!(!invalidated(&s.db, later, s.server, s.invoker).unwrap());
    }
}
