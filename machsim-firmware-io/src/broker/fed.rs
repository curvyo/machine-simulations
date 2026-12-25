//! What a stretch of the sender's bytes comes to once the fault stage has seen it.

/// What one stretch of the sender's bytes comes to.
#[derive(Debug, Default)]
pub(crate) struct Fed {
    /// What goes to the firmware.
    pub(crate) send: Vec<u8>,
    /// What goes back to the sender at once: replies the harness gives itself.
    pub(crate) reply: Vec<u8>,
    /// The sender's connection is closed now (a `drop` fault).
    pub(crate) close: bool,
    /// The tap is armed for a delayed reply before these places of `send` go upstream (a `delay` fault at a line).
    pub(crate) arms: Vec<Arm>,
}

/// The tap is to wait for reply number `seq` (fault `index`) before the byte at `offset` of the bytes sent upstream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Arm {
    pub(crate) offset: usize,
    pub(crate) index: usize,
    pub(crate) seq: u64,
}

impl Fed {
    pub(super) fn merge(&mut self, other: Fed) {
        let base = self.send.len();
        self.arms.extend(other.arms.into_iter().map(|arm| Arm {
            offset: arm.offset + base,
            ..arm
        }));
        self.send.extend(other.send);
        self.reply.extend(other.reply);
        self.close |= other.close;
    }
}
