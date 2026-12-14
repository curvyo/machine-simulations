//! The tool plan of a run: the tool in the spindle at the start and the tools mounted instead of the ones the
//! program asks for (spec hzak, part C).

use crate::ToolNumber;
use crate::job::{JobValues, Mount};

/// What a job says about the tools of a run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolPlan {
    /// The tool in the spindle at time 0; `None` is today's default tool.
    pub start: Option<ToolNumber>,
    /// Tools mounted instead of the ones the program asks for.
    pub mounts: Vec<Mount>,
    /// Stop at a manual tool change and wait for `Continue`.
    pub confirm: bool,
}

impl ToolPlan {
    /// The plan of a job.
    #[must_use]
    pub fn of(values: &JobValues) -> ToolPlan {
        ToolPlan {
            start: values.start_tool.map(ToolNumber),
            mounts: values.mounts.clone(),
            confirm: values.confirm,
        }
    }

    /// The tool that goes in when the program asks for `program`.
    #[must_use]
    pub fn mounted(&self, program: ToolNumber) -> ToolNumber {
        ToolNumber(suggested(&self.mounts, program.0))
    }
}

/// The tool the mount table puts in when the program asks for `program` (that tool itself without an entry).
#[must_use]
pub fn suggested(mounts: &[Mount], program: u32) -> u32 {
    mounts
        .iter()
        .find(|mount| mount.program == program)
        .map_or(program, |mount| mount.tool)
}

/// The job with `tool` mounted when the program asks for `program`: the entry is replaced, and removed when `tool` is
/// the program's own number.
#[must_use]
pub fn with_mount(values: &JobValues, program: u32, tool: u32) -> JobValues {
    let mut out = values.clone();
    out.mounts.retain(|mount| mount.program != program);
    if tool != program {
        out.mounts.push(Mount { program, tool });
        out.mounts.sort_by_key(|mount| mount.program);
    }
    out
}
