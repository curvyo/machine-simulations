//! `Hello.controllers`: which controllers the server finds a program for now, and why not (spec s9ke part B).

use std::path::PathBuf;

use machsim_core::stream::{ControllerId, ControllerInfo};
use machsim_firmware_io::{locate, locate_fluidnc, locate_g2core, locate_linuxcnc};

use crate::args::Controller;

impl From<ControllerId> for Controller {
    fn from(id: ControllerId) -> Controller {
        match id {
            ControllerId::Grblhal => Controller::Grblhal,
            ControllerId::Linuxcnc => Controller::Linuxcnc,
            ControllerId::Fluidnc => Controller::Fluidnc,
            ControllerId::G2core => Controller::G2core,
        }
    }
}

impl From<Controller> for ControllerId {
    fn from(controller: Controller) -> ControllerId {
        match controller {
            Controller::Grblhal => ControllerId::Grblhal,
            Controller::Linuxcnc => ControllerId::Linuxcnc,
            Controller::Fluidnc => ControllerId::Fluidnc,
            Controller::G2core => ControllerId::G2core,
        }
    }
}

/// The four controllers with the answer of `lookup` (the path of the program, or why there is none), in the picker's order.
pub fn list_with(lookup: impl Fn(ControllerId) -> Result<(), String>) -> Vec<ControllerInfo> {
    ControllerId::ALL
        .into_iter()
        .map(|id| ControllerInfo::of(id, lookup(id)))
        .collect()
}

/// The controllers as the firmware lookup of this process finds them now; the `--firmware` path counts for the controller
/// it was given for.
pub fn list(firmware: Option<&(Controller, PathBuf)>) -> Vec<ControllerInfo> {
    list_with(|id| {
        let given = firmware
            .filter(|(controller, _)| ControllerId::from(*controller) == id)
            .map(|(_, path)| path.as_path());
        match id {
            ControllerId::Grblhal => locate(given).map(drop),
            ControllerId::Linuxcnc => locate_linuxcnc(given).map(drop),
            ControllerId::Fluidnc => locate_fluidnc(given).map(drop),
            ControllerId::G2core => locate_g2core(given).map(drop),
        }
        .map_err(|error| error.to_string())
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use machsim_core::stream::PaceKind;
    use machsim_firmware_io::{locate, locate_fluidnc, locate_g2core, locate_linuxcnc};

    use super::*;

    /// Spec s9ke criterion 15: a lookup that finds only the grblHAL simulator.
    #[test]
    fn a_lookup_that_finds_only_grblhal_lists_the_others_with_the_path_and_the_build_script() {
        let missing = Path::new("/nonexistent/program");
        let list = list_with(|id| match id {
            ControllerId::Grblhal => Ok(()),
            ControllerId::Linuxcnc => locate_linuxcnc(Some(missing))
                .map(drop)
                .map_err(|e| e.to_string()),
            ControllerId::Fluidnc => locate_fluidnc(Some(missing))
                .map(drop)
                .map_err(|e| e.to_string()),
            ControllerId::G2core => locate_g2core(Some(missing))
                .map(drop)
                .map_err(|e| e.to_string()),
        });
        assert_eq!(
            list.iter()
                .map(|c| (c.name.name(), c.available))
                .collect::<Vec<_>>(),
            [
                ("grblhal", true),
                ("linuxcnc", false),
                ("fluidnc", false),
                ("g2core", false)
            ]
        );
        for controller in &list[1..] {
            let reason = controller.reason.as_deref().unwrap();
            assert!(reason.contains("/nonexistent/program"), "{reason}");
            assert!(
                reason.contains(&format!("scripts/build_{}.sh", controller.name.name())),
                "{reason}"
            );
        }
        assert_eq!(
            list.iter().map(|c| (c.pace, c.setup)).collect::<Vec<_>>(),
            [
                (PaceKind::Free, true),
                (PaceKind::RealTimeOnly, false),
                (PaceKind::FastOnly, false),
                (PaceKind::FastOnly, false),
            ]
        );
        // The real lookup with a path that is not there says the same for the controller it was given for.
        let given = (Controller::Fluidnc, PathBuf::from("/nonexistent/fluidnc"));
        let real = super::list(Some(&given));
        assert!(!real[2].available);
        assert!(
            real[2]
                .reason
                .as_deref()
                .unwrap()
                .contains("/nonexistent/fluidnc")
        );
        let _ = locate(None);
    }
}
