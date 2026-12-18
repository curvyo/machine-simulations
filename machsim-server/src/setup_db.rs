//! Resolves a `db:<id>` machine name to the machine, its facts and the setup lines of its database entry (spec 95sn).

use machsim_core::Machine;
use machsim_core::catalog::{Catalog, MachineFacts, PREFIX, db_id};
use machsim_core::changer::Changer;

/// A machine from the machine database as the run needs it.
#[derive(Clone, Debug)]
pub struct DbMachine {
    /// `db:<id>`; for an entry with variants the full name of the combination (`db:<entry>--<variant>--<variant>`).
    pub name: String,
    /// The lines grblHAL gets before every other setup line.
    pub lines: Vec<String>,
}

/// The full name of a `db:` machine (an entry with variants: its default combination); any other name, and a name the
/// snapshot does not resolve, comes back as it is.
pub(crate) fn canonical_name(name: &str) -> String {
    db_id(name)
        .and_then(|id| Catalog::load().ok()?.resolve(id).ok())
        .map_or_else(
            || name.to_owned(),
            |mapped| format!("{PREFIX}{}", mapped.id),
        )
}

/// The machine of the entry or combination `name` (`db:<id>`; an entry with variants is its default combination), its changer, facts and setup lines. `blame` words an error for the place
/// the name came from.
///
/// # Errors
/// One line: the snapshot cannot be read or has no such entry.
pub(crate) fn db_machine(
    name: &str,
    blame: impl FnOnce(String) -> String,
) -> Result<(Machine, Changer, MachineFacts, DbMachine), String> {
    let id = db_id(name).unwrap_or_default();
    let mapped = Catalog::load()
        .map_err(|error| error.to_string())
        .and_then(|catalog| catalog.resolve(id).map_err(|error| error.to_string()))
        .map_err(blame)?;
    // A database machine has no setter and no plate, so there is no file the pads or slots could be named from.
    let db = DbMachine {
        name: format!("{PREFIX}{}", mapped.id),
        lines: mapped.setup_lines(),
    };
    let facts = mapped.machine_facts();
    Ok((mapped.config.machine, mapped.config.changer, facts, db))
}

#[cfg(test)]
mod tests {
    use super::canonical_name;

    #[test]
    fn an_entry_with_variants_is_named_by_its_default_combination() {
        let full = "db:ortur-laser-master-3--lu2-10a--none";
        assert_eq!(canonical_name("db:ortur-laser-master-3"), full);
        assert_eq!(canonical_name(full), full);
        assert_eq!(canonical_name("hobby-router"), "hobby-router");
        assert_eq!(canonical_name("db:gone"), "db:gone");
    }
}
