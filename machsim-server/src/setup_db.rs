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
    /// The mapping's assumed switches were left out because the controller simulates none (spec anjs part A1).
    pub switches_dropped: bool,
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
    grblhal: bool,
    blame: impl FnOnce(String) -> String,
) -> Result<(Machine, Changer, MachineFacts, DbMachine), String> {
    let id = db_id(name).unwrap_or_default();
    let mut mapped = Catalog::load()
        .map_err(|error| error.to_string())
        .and_then(|catalog| catalog.resolve(id).map_err(|error| error.to_string()))
        .map_err(blame)?;
    // Switches are simulated with grblHAL only: another controller runs the machine as before this spec, without them.
    let switches_dropped = !grblhal && !mapped.config.machine.switches().is_empty();
    if switches_dropped {
        mapped.config.machine = mapped.config.machine.clone().with_switches(Vec::new());
        mapped.facts.retain(|row| row.key != "switch_positions");
    }
    // A database machine has no setter and no plate, so there is no file the pads or slots could be named from.
    let db = DbMachine {
        name: format!("{PREFIX}{}", mapped.id),
        lines: mapped.setup_lines(),
        switches_dropped,
    };
    let facts = mapped.machine_facts();
    Ok((mapped.config.machine, mapped.config.changer, facts, db))
}

#[cfg(test)]
mod tests {
    use super::{canonical_name, db_machine};

    const VF1: &str = "db:unclephil-volksfraese-vf1";

    /// Spec anjs part A1, criterion 33: another controller runs the catalog machine as before, without its assumed switches.
    #[test]
    fn a_controller_without_switches_gets_the_machine_without_them_and_without_the_homing_lines() {
        let (machine, _, facts, db) = db_machine(VF1, false, |message| message).unwrap();
        assert_eq!(machine.switches().len(), 0);
        assert!(db.switches_dropped);
        assert!(
            db.lines
                .iter()
                .all(|line| line != "$22=9" && !line.starts_with("$23="))
        );
        // Frage 8jfp: a machine without switches has homing off (the lines go to grblHAL only).
        assert_eq!(db.lines.len(), 13);
        assert_eq!(db.lines[12], "$22=0");
        assert!(facts.facts.iter().all(|row| row.key != "switch_positions"));
        // With grblHAL it keeps them.
        let (machine, _, facts, db) = db_machine(VF1, true, |message| message).unwrap();
        assert_eq!(machine.switches().len(), 3);
        assert!(!db.switches_dropped);
        assert_eq!(&db.lines[12..15], ["$22=9", "$23=3", "$27=1.000"]);
        assert!(facts.facts.iter().any(|row| row.key == "switch_positions"));
    }

    #[test]
    fn an_entry_with_variants_is_named_by_its_default_combination() {
        let full = "db:ortur-laser-master-3--lu2-10a--none";
        assert_eq!(canonical_name("db:ortur-laser-master-3"), full);
        assert_eq!(canonical_name(full), full);
        assert_eq!(canonical_name("hobby-router"), "hobby-router");
        assert_eq!(canonical_name("db:gone"), "db:gone");
    }
}
