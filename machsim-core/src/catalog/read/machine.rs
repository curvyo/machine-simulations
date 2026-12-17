//! Reads the `[machine]` table of an entry or of one of its variants.

use std::ops::Range;

use toml::de::DeTable;

use super::Reader;
use crate::catalog::entry::{ControllerName, Sourced};
use crate::catalog::values::{above_zero, find, numbers, one_of, text, truth};
use crate::catalog::wire::Kind;
use crate::{FeedRate, Mm};

/// What `[machine]` states; a variant states no `kind`.
pub(super) struct MachineValues {
    pub kind: Option<Sourced<Kind>>,
    pub controller: Option<Sourced<ControllerName>>,
    pub work_area: Option<Sourced<[Mm; 2]>>,
    pub max_speed: Option<Sourced<FeedRate>>,
    pub homing: Option<Sourced<bool>>,
    /// Where the table's key is, for errors about what it lacks.
    pub key_span: Range<usize>,
}

impl Reader<'_> {
    /// The `[machine]` table of `root`: the entry's (`base`, `kind` required) or a variant's (no `kind`).
    pub(super) fn machine(&mut self, root: &DeTable<'_>, base: bool) -> Option<MachineValues> {
        let allowed = ["kind", "controller", "work_area", "max_speed", "homing"];
        let Some((key, table)) = self.named_table(root, "machine", &allowed) else {
            if base && find(root, "machine").is_none() {
                self.fail(&(0..0), "missing table `[machine]`");
            }
            return None;
        };
        let found_kind = find(table, "kind");
        let kind = if base {
            if found_kind.is_none() {
                self.fail(&key.span(), "missing key `machine.kind`");
            }
            found_kind.and_then(|found| {
                self.sourced("machine.kind", found, |v| {
                    Ok(if one_of(v, &["laser", "cnc"])? == "laser" {
                        Kind::Laser
                    } else {
                        Kind::Cnc
                    })
                })
            })
        } else {
            if let Some((kind_key, _)) = found_kind {
                self.fail(
                    &kind_key.span(),
                    "`machine.kind` is the same for every variant; a variant cannot state it",
                );
            }
            None
        };
        let controller = self.optional((table, "controller"), "machine", |v| {
            let name = text(v).ok_or_else(|| controller_shape().to_owned())?;
            ControllerName::new(&name).ok_or_else(|| controller_shape().to_owned())
        });
        let work_area = self.optional((table, "work_area"), "machine", |v| {
            numbers::<2>(v)
                .filter(|pair| pair.iter().all(|n| *n > 0.0))
                .map(|pair| pair.map(Mm))
                .ok_or_else(|| "must be [x, y], two numbers above 0".to_owned())
        });
        let max_speed = self.optional((table, "max_speed"), "machine", |v| {
            above_zero(v, "a number").map(FeedRate)
        });
        let homing = self.optional((table, "homing"), "machine", truth);
        Some(MachineValues {
            kind,
            controller,
            work_area,
            max_speed,
            homing,
            key_span: key.span(),
        })
    }
}

fn controller_shape() -> &'static str {
    "must be a lower case name of a-z, 0-9 and -, 2 to 32 characters (`grbl`, `redline`)"
}
