//! The G-code text of a run, one entry per physical line.

/// The program a run was made from; line `n` (1-based) is `lines()[n - 1]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    lines: Vec<String>,
}

impl Program {
    /// A program from its lines (no line break inside any of them).
    #[must_use]
    pub fn new(lines: Vec<String>) -> Program {
        Program { lines }
    }

    /// The physical lines of `text`: blank lines count, a final line break does not start a line.
    #[must_use]
    pub fn from_text(text: &str) -> Program {
        Program::new(text.lines().map(str::to_owned).collect())
    }

    /// The lines, in order.
    #[must_use]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// The number of lines.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// No line at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}
