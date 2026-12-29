//! Use explicit relationships between visible messages only. A relation
//! changes presentation order and never grants identity or authorizes an action.
use super::Item;
use std::collections::HashMap;

fn root(parent: &mut [usize], mut at: usize) -> usize {
    while parent[at] != at {
        parent[at] = parent[parent[at]];
        at = parent[at];
    }
    at
}

fn valid(id: &str) -> bool {
    id.len() <= 512
        && id.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
        && id
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'<' | b'>'))
}

pub(super) fn groups(mail: &[Item], rows: &[usize]) -> Vec<usize> {
    let mut ids = HashMap::with_capacity(rows.len());
    for (pos, &i) in rows.iter().enumerate() {
        let item = &mail[i];
        let id = item.data.id.as_str();
        if valid(id) {
            ids.entry((item.account.as_str(), id))
                .and_modify(|v| *v = None)
                .or_insert(Some(pos));
        }
    }
    let mut parents: Vec<_> = (0..rows.len()).collect();
    for (pos, &i) in rows.iter().enumerate() {
        let item = &mail[i];
        let d = &item.data;
        // Choose one nearest unambiguous parent. A forged list of references
        // cannot merge several existing conversations together at once.
        let target = d
            .references
            .iter()
            .rev()
            .take(32)
            .chain([&d.in_reply_to])
            .filter(|s| s.as_str() != d.id && valid(s))
            .find_map(|s| {
                ids.get(&(item.account.as_str(), s.as_str()))
                    .copied()
                    .flatten()
            });
        if let Some(target) = target {
            let a = root(&mut parents, pos);
            let b = root(&mut parents, target);
            parents[a.max(b)] = a.min(b);
        }
    }
    for i in 0..rows.len() {
        parents[i] = root(&mut parents, i);
    }
    parents
}

pub(super) fn adjacent(mail: &[Item], rows: &mut [usize]) {
    let groups = groups(mail, rows);
    let mut order = vec![0; mail.len()];
    for (&i, group) in rows.iter().zip(groups) {
        order[i] = group;
    }
    // Stable sort preserves date order inside a group and the first visible
    // member's position as the conversation's representative.
    rows.sort_by_key(|&i| order[i]);
}

pub(super) fn members(mail: &[Item], rows: &[usize], selected: usize) -> Vec<usize> {
    let Some(pos) = rows.iter().position(|&i| i == selected) else {
        return Vec::new();
    };
    let groups = groups(mail, rows);
    rows.iter()
        .zip(&groups)
        .filter_map(|(&i, &group)| (group == groups[pos]).then_some(i))
        .collect()
}
