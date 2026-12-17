//! Finds the machine a `db:` name stands for: an entry, a combination of one, or an entry's default combination.

use super::ResolveError;
use super::entry::Entry;

/// Why a name found nothing.
pub(super) enum Failure {
    /// No entry starts the name.
    Unknown,
    /// The entry exists but the name is wrong about its variants.
    Error(ResolveError),
}

/// The entry an entry or combination belongs to (the file's id).
fn document(entry: &Entry) -> &str {
    entry.base.as_deref().unwrap_or(&entry.id)
}

/// The machine named `name` (without `db:`) in `entries`, sorted by id.
pub(super) fn lookup<'a>(entries: &'a [Entry], name: &str) -> Result<&'a Entry, Failure> {
    if let Some(found) = entries.iter().find(|entry| entry.id == name) {
        return Ok(found);
    }
    if let Some(found) = entries
        .iter()
        .find(|entry| entry.default && entry.base.as_deref() == Some(name))
    {
        return Ok(found);
    }
    // The entry is the longest file id the name starts with, followed by `--`.
    let document = entries
        .iter()
        .map(document)
        .filter(|id| {
            name.strip_prefix(id)
                .is_some_and(|rest| rest.starts_with("--"))
        })
        .max_by_key(|id| id.len())
        .ok_or(Failure::Unknown)?;
    let chosen: Vec<&str> = name[document.len() + 2..].split("--").collect();
    let combos: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.base.as_deref() == Some(document))
        .collect();
    let axes: Vec<&str> = combos.first().map_or_else(Vec::new, |entry| {
        entry.variants.iter().map(|v| v.axis.as_str()).collect()
    });
    let error = |error| Failure::Error(error);
    if chosen.len() != axes.len() {
        let axes_text = if axes.is_empty() {
            "; it takes no variant id".to_owned()
        } else {
            format!(" ({}); name one variant of each", axes.join(", "))
        };
        return Err(error(ResolveError::VariantCount {
            name: name.to_owned(),
            entry: document.to_owned(),
            count: axes.len(),
            axes: axes_text,
        }));
    }
    for (position, (axis, variant)) in axes.iter().zip(&chosen).enumerate() {
        // The axis's variants in the order of the database's file.
        let mut found: Vec<(u32, &str)> = Vec::new();
        for combo in &combos {
            let choice = &combo.variants[position];
            if !found.iter().any(|(_, id)| *id == choice.id) {
                found.push((choice.index, choice.id.as_str()));
            }
        }
        found.sort_by_key(|(index, _)| *index);
        let ids: Vec<&str> = found.into_iter().map(|(_, id)| id).collect();
        if !ids.contains(variant) {
            return Err(error(ResolveError::NoSuchVariant {
                name: name.to_owned(),
                entry: document.to_owned(),
                variant: (*variant).to_owned(),
                axis: (*axis).to_owned(),
                ids: ids.join(", "),
            }));
        }
    }
    Err(Failure::Unknown)
}
