//! A three-way merge of keyed items (an album by its URI, a genre by its id): what each side
//! changed since the version both last agreed on (the base) is kept.
//!
//! - added on either side: kept;
//! - removed on one side and left as it was on the other: gone;
//! - removed on one side and edited on the other: the edit wins, so nothing edited is lost;
//! - edited on one side: that side's;
//! - edited on both to different values: `both` decides.
//!
//! Without a base (two computers that never agreed) nothing counts as removed: the result
//! is everything either side has. The order is the other side's (`theirs`), with this
//! side's additions after it.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow};
use serde_json::Value;

/// How the items of a list are matched and merged.
pub(super) struct Items {
    /// What makes two items the same one; `None` for an item that has no key.
    pub key: Key,
    /// The item changed on both sides: `mine` and `theirs` into one.
    pub both: Both,
}

/// An item's key, `None` when it has none.
pub(super) type Key = Box<dyn Fn(&Value) -> Option<String>>;

/// Two sides' edits of one item into one: `(mine, theirs)`.
pub(super) type Both = fn(&Value, &Value) -> Value;

/// Merges three lists of items. An item without a key is an error: such a list can't be
/// merged item by item.
pub(super) fn list(
    base: &[Value],
    mine: &[Value],
    theirs: &[Value],
    items: &Items,
) -> Result<Vec<Value>> {
    let keyed = |list: &[Value]| -> Result<Vec<(String, Value)>> {
        list.iter()
            .map(|item| {
                let key = (items.key)(item).ok_or_else(|| anyhow!("an item has no key: {item}"))?;
                Ok((key, item.clone()))
            })
            .collect()
    };
    let merged = pairs(&keyed(base)?, &keyed(mine)?, &keyed(theirs)?, items.both);
    Ok(merged.into_iter().map(|(_, item)| item).collect())
}

/// Merges three lists of `(key, value)`, as [`list`] does. An object's entries go through
/// this too ([`map`]).
pub(super) fn pairs(
    base: &[(String, Value)],
    mine: &[(String, Value)],
    theirs: &[(String, Value)],
    both: Both,
) -> Vec<(String, Value)> {
    let index = |list: &'_ [(String, Value)]| -> HashMap<String, Value> {
        let mut map = HashMap::new();
        for (key, value) in list {
            map.entry(key.clone()).or_insert_with(|| value.clone());
        }
        map
    };
    let (b, m) = (index(base), index(mine));
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (key, t) in theirs {
        if !seen.insert(key.clone()) {
            continue;
        }
        let kept = match (b.get(key), m.get(key)) {
            (base, Some(m)) => Some(pick(base, m, t, both)),
            // Removed here: gone, unless the other side edited it.
            (Some(base), None) => (t != base).then(|| t.clone()),
            (None, None) => Some(t.clone()),
        };
        out.extend(kept.map(|value| (key.clone(), value)));
    }
    for (key, m) in mine {
        if !seen.insert(key.clone()) {
            continue;
        }
        // Not on the other side: added here, or removed there (gone unless edited here).
        if b.get(key).is_none_or(|base| m != base) {
            out.push((key.clone(), m.clone()));
        }
    }
    out
}

/// Merges three JSON objects entry by entry. Anything but an object (a missing base) is
/// empty.
pub(super) fn map(base: &Value, mine: &Value, theirs: &Value, both: Both) -> Value {
    let entries = |value: &Value| -> Vec<(String, Value)> {
        value
            .as_object()
            .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default()
    };
    let merged = pairs(&entries(base), &entries(mine), &entries(theirs), both);
    Value::Object(merged.into_iter().collect())
}

fn pick(base: Option<&Value>, mine: &Value, theirs: &Value, both: Both) -> Value {
    if mine == theirs || base == Some(theirs) {
        mine.clone()
    } else if base == Some(mine) {
        theirs.clone()
    } else {
        both(mine, theirs)
    }
}
