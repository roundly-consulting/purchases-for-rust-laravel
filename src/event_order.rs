//! Which provider event may overwrite a row (the PHP `EventOrder`): compared to the whole second,
//! an older event never overwrites a newer one, and a refund is final unless something provably
//! newer reverses it.

use laravel::time::Timestamp;

use crate::enums::Status;
use crate::time::second;

/// Whether `incoming` is older than the event already `applied`.
#[must_use]
pub fn is_stale(applied: Option<Timestamp>, incoming: Option<Timestamp>) -> bool {
    match (applied.map(second), incoming.map(second)) {
        (Some(applied), Some(incoming)) => incoming < applied,
        _ => false,
    }
}

/// Whether an event at `incoming` moving a row from `current` to `next` may be applied.
#[must_use]
pub fn permits(applied: Option<Timestamp>, current: Option<Status>, incoming: Option<Timestamp>, next: Status) -> bool {
    if is_stale(applied, incoming) {
        return false;
    }
    if current != Some(Status::Refunded) || next == Status::Refunded {
        return true;
    }
    match (applied.map(second), incoming.map(second)) {
        (Some(applied), Some(incoming)) => incoming > applied,
        _ => false,
    }
}

/// The later of the two, to the second.
#[must_use]
pub fn latest(applied: Option<Timestamp>, incoming: Option<Timestamp>) -> Option<Timestamp> {
    match (applied.map(second), incoming.map(second)) {
        (Some(applied), Some(incoming)) => Some(if incoming > applied { incoming } else { applied }),
        (applied, incoming) => applied.or(incoming),
    }
}
