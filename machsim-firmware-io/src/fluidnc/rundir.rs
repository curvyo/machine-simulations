//! The directory a FluidNC run starts in: its machine config and the preset settings of its emulated NVS.

use std::path::Path;

use crate::Error;

/// The shipped machine config, relative to the repository root.
const CONFIG: &str = "firmware-configs/fluidnc/machsim-3axis/config.yaml";

/// Writes `native_localfs/config.yaml` and the NVS files that move telnet to `port` and switch HTTP off.
///
/// FluidNC's default telnet port 23 needs root and its emulator retries `bind()` forever; the NVS file of a setting is
/// the setting's value as a little-endian integer (`Telnet.Port` an `int32`, `HTTP.Enable` an `int8`).
pub(super) fn prepare(workdir: &Path, port: u16) -> Result<(), Error> {
    let config = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(CONFIG);
    let local = workdir.join("native_localfs");
    let nvs = workdir.join("native_nvs");
    for dir in [&local, &nvs] {
        std::fs::create_dir_all(dir).map_err(Error::io("create the FluidNC run directory"))?;
    }
    std::fs::copy(&config, local.join("config.yaml"))
        .map_err(Error::io("copy the FluidNC config"))?;
    std::fs::write(nvs.join("Telnet.Port"), i32::from(port).to_le_bytes())
        .map_err(Error::io("preset the telnet port"))?;
    std::fs::write(nvs.join("HTTP.Enable"), [0_u8]).map_err(Error::io("switch HTTP off"))
}
