// Written by scripts/sync_machine_database.py from machsim-core/data/machine-database/; do not edit.
//! The pinned snapshot of curvyo/machine-database: its commit and date, and the entries sorted by id.

/// The database's commit.
pub(super) const COMMIT: &str = "a8e705bb07ca36c5ee27db0b011db4afbdaf98e9";

/// The day of the commit (ISO 8601).
pub(super) const DATE: &str = "2026-12-14";

/// `(id, text)` of every entry, sorted by id.
#[rustfmt::skip]
pub(super) const ENTRIES: &[(&str, &str)] = &[
    ("atomstack-a5-pro", include_str!("../../data/machine-database/data/machines/atomstack-a5-pro.toml")),
    ("creality-falcon2-12w", include_str!("../../data/machine-database/data/machines/creality-falcon2-12w.toml")),
    ("creality-falcon2-22w", include_str!("../../data/machine-database/data/machines/creality-falcon2-22w.toml")),
    ("creality-falcon2-40w", include_str!("../../data/machine-database/data/machines/creality-falcon2-40w.toml")),
    ("foxalien-4040-xe", include_str!("../../data/machine-database/data/machines/foxalien-4040-xe.toml")),
    ("foxalien-masuter-pro", include_str!("../../data/machine-database/data/machines/foxalien-masuter-pro.toml")),
    ("neje-master-2s-max", include_str!("../../data/machine-database/data/machines/neje-master-2s-max.toml")),
    ("ortur-laser-master-3", include_str!("../../data/machine-database/data/machines/ortur-laser-master-3.toml")),
    ("sainsmart-genmitsu-3018-prover-v2", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-3018-prover-v2.toml")),
    ("sainsmart-genmitsu-3020-pro-max", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-3020-pro-max.toml")),
    ("sainsmart-genmitsu-3020-pro-max-v2", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-3020-pro-max-v2.toml")),
    ("sainsmart-genmitsu-4040-pro", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-4040-pro.toml")),
    ("sainsmart-genmitsu-proverxl-4030", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-proverxl-4030.toml")),
    ("sainsmart-genmitsu-proverxl-4030-v2", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-proverxl-4030-v2.toml")),
    ("sculpfun-s10", include_str!("../../data/machine-database/data/machines/sculpfun-s10.toml")),
    ("sienci-altmill-2x4", include_str!("../../data/machine-database/data/machines/sienci-altmill-2x4.toml")),
    ("sienci-altmill-4x4", include_str!("../../data/machine-database/data/machines/sienci-altmill-4x4.toml")),
    ("sienci-altmill-4x8", include_str!("../../data/machine-database/data/machines/sienci-altmill-4x8.toml")),
    ("sienci-longmill-mk2-12x30", include_str!("../../data/machine-database/data/machines/sienci-longmill-mk2-12x30.toml")),
    ("sienci-longmill-mk2-30x30", include_str!("../../data/machine-database/data/machines/sienci-longmill-mk2-30x30.toml")),
    ("sienci-longmill-mk2-48x30", include_str!("../../data/machine-database/data/machines/sienci-longmill-mk2-48x30.toml")),
    ("twotrees-tts-55-pro", include_str!("../../data/machine-database/data/machines/twotrees-tts-55-pro.toml")),
    ("xtool-d1-pro", include_str!("../../data/machine-database/data/machines/xtool-d1-pro.toml")),
];
