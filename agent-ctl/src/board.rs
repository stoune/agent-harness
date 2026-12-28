//! Read-only board over the task cards of one local clone.
//!
//! This module holds the pure rules: which copy of a card wins and which column
//! it belongs to. `snapshot` gathers the data and `server` shows it on a local page.

pub mod server;
pub mod snapshot;

use serde::Serialize;

/// One worktree's copy of a card, as input to `pick_copy`.
#[derive(Debug, Clone, Copy)]
pub struct Copy<'a> {
    pub label: &'a str,
    pub status: &'a str,
    pub selected: bool,
    /// The copy takes part in the choice without a claim.
    pub counted: bool,
    /// The copy lives in the worktree that owns the claim.
    pub claim_owner: bool,
}

fn progress_rank(status: &str) -> u8 {
    match status {
        "done" => 3,
        "local_accepted" => 2,
        "in_progress" | "blocked" => 1,
        _ => 0,
    }
}

/// Index of the winning copy: the claim owner's, otherwise the counted copy with
/// the furthest status, then the selected worktree, then label order.
pub fn pick_copy(copies: &[Copy<'_>]) -> Option<usize> {
    if let Some(index) = copies.iter().position(|copy| copy.claim_owner) {
        return Some(index);
    }
    copies
        .iter()
        .enumerate()
        .filter(|(_, copy)| copy.counted)
        .min_by_key(|(_, copy)| {
            (
                std::cmp::Reverse(progress_rank(copy.status)),
                !copy.selected,
                copy.label,
            )
        })
        .map(|(index, _)| index)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    Done,
    NeedsYou,
    InProgress,
    Next,
    Backlog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Accept,
    Question,
    Blocked,
    ClaimExpired,
    ClaimUnreadable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Attention {
    pub reason: Reason,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct ClaimFacts<'a> {
    pub live_status: &'a str,
    pub note: &'a str,
    pub expired: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub column: Column,
    pub attention: Option<Attention>,
    pub unclaimed: bool,
}

/// `claim_unreadable`: a claim exists, but its owner and state are unknown.
pub fn place(
    status: &str,
    claim: Option<ClaimFacts<'_>>,
    claim_unreadable: bool,
    has_blockers: bool,
) -> Placement {
    let plain = |column| Placement {
        column,
        attention: None,
        unclaimed: false,
    };
    if status == "done" {
        return plain(Column::Done);
    }
    let active = claim.filter(|claim| !claim.expired);
    let live = active.map(|claim| claim.live_status);
    let note = claim
        .map(|claim| claim.note)
        .filter(|note| !note.is_empty())
        .map(str::to_string);
    let attention = if status == "local_accepted" || live == Some("local_accepted") {
        Some((Reason::Accept, None))
    } else if live == Some("blocked") {
        Some((Reason::Question, note))
    } else if status == "blocked" {
        Some((Reason::Blocked, note))
    } else if claim.is_some_and(|claim| claim.expired) {
        Some((Reason::ClaimExpired, note))
    } else if claim_unreadable {
        Some((Reason::ClaimUnreadable, None))
    } else {
        None
    };
    if let Some((reason, message)) = attention {
        return Placement {
            column: Column::NeedsYou,
            attention: Some(Attention { reason, message }),
            unclaimed: false,
        };
    }
    if active.is_some() || status == "in_progress" {
        return Placement {
            column: Column::InProgress,
            attention: None,
            unclaimed: active.is_none(),
        };
    }
    if status == "ready" && !has_blockers {
        return plain(Column::Next);
    }
    plain(Column::Backlog)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy<'a>(label: &'a str, status: &'a str) -> Copy<'a> {
        Copy {
            label,
            status,
            selected: false,
            counted: true,
            claim_owner: false,
        }
    }

    #[test]
    fn claim_owner_wins_even_when_unchanged_and_behind() {
        let owner = Copy {
            counted: false,
            claim_owner: true,
            ..copy("b", "ready")
        };
        assert_eq!(pick_copy(&[copy("a", "done"), owner]), Some(1));
    }

    #[test]
    fn furthest_status_then_selected_then_label() {
        assert_eq!(
            pick_copy(&[copy("a", "ready"), copy("b", "blocked")]),
            Some(1)
        );
        assert_eq!(
            pick_copy(&[copy("a", "local_accepted"), copy("b", "done")]),
            Some(1)
        );
        let selected = Copy {
            selected: true,
            ..copy("z", "in_progress")
        };
        assert_eq!(pick_copy(&[copy("a", "blocked"), selected]), Some(1));
        assert_eq!(
            pick_copy(&[copy("b", "ready"), copy("a", "deferred")]),
            Some(1)
        );
        let stale = Copy {
            counted: false,
            ..copy("a", "done")
        };
        assert_eq!(pick_copy(&[stale]), None);
    }

    fn claim(live_status: &str, expired: bool) -> Option<ClaimFacts<'_>> {
        Some(ClaimFacts {
            live_status,
            note: "why",
            expired,
        })
    }

    fn reason(placement: &Placement) -> Option<Reason> {
        placement.attention.as_ref().map(|a| a.reason)
    }

    #[test]
    fn column_rules_apply_in_order() {
        assert_eq!(
            place("done", claim("blocked", false), false, true).column,
            Column::Done
        );
        assert_eq!(
            reason(&place(
                "local_accepted",
                claim("blocked", false),
                false,
                false
            )),
            Some(Reason::Accept)
        );
        assert_eq!(
            reason(&place(
                "ready",
                claim("local_accepted", false),
                false,
                false
            )),
            Some(Reason::Accept)
        );
        let question = place("blocked", claim("blocked", false), false, false);
        assert_eq!(reason(&question), Some(Reason::Question));
        assert_eq!(question.attention.unwrap().message.as_deref(), Some("why"));
        let blocked = place("blocked", None, false, false);
        assert_eq!(reason(&blocked), Some(Reason::Blocked));
        assert_eq!(blocked.attention.unwrap().message, None);
        assert_eq!(
            reason(&place("in_progress", claim("blocked", true), false, false)),
            Some(Reason::ClaimExpired)
        );
        let claimed = place("ready", claim("in_progress", false), false, false);
        assert_eq!(
            (claimed.column, claimed.unclaimed),
            (Column::InProgress, false)
        );
        let unclaimed = place("in_progress", None, false, false);
        assert_eq!(
            (unclaimed.column, unclaimed.unclaimed),
            (Column::InProgress, true)
        );
        // A claim that cannot be read may belong to someone, so it is not "next".
        assert_eq!(
            reason(&place("ready", None, true, false)),
            Some(Reason::ClaimUnreadable)
        );
        assert_eq!(place("done", None, true, false).column, Column::Done);
        assert_eq!(place("ready", None, false, false).column, Column::Next);
        assert_eq!(place("ready", None, false, true).column, Column::Backlog);
        assert_eq!(
            place("proposed", None, false, false).column,
            Column::Backlog
        );
    }
}
