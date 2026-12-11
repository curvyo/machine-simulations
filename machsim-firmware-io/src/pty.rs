//! Opens a pty pair in raw mode and names its slave device.

use std::fs::File;
use std::path::PathBuf;

use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{OptionalActions, tcgetattr, tcsetattr};

use crate::Error;

/// A pty master and the path of its slave, which a program opens as a serial port.
pub(crate) struct Pty {
    pub(crate) master: File,
    pub(crate) slave: PathBuf,
}

pub(crate) fn open() -> Result<Pty, Error> {
    let fail = |e: rustix::io::Errno| Error::Pty(e.to_string());
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).map_err(fail)?;
    grantpt(&master).map_err(fail)?;
    unlockpt(&master).map_err(fail)?;
    let name = ptsname(&master, Vec::new()).map_err(fail)?;
    // Raw: no echo, no line editing, no CR/LF translation; the baud rate of a pty is never used.
    let mut settings = tcgetattr(&master).map_err(fail)?;
    settings.make_raw();
    tcsetattr(&master, OptionalActions::Now, &settings).map_err(fail)?;
    let slave = PathBuf::from(
        name.to_str()
            .map_err(|_| Error::Pty("slave name is not text".into()))?,
    );
    Ok(Pty {
        master: File::from(master),
        slave,
    })
}
