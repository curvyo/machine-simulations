// Written by scripts/sync_machine_database.py from machsim-core/data/machine-database/; do not edit.
//! The pinned snapshot of curvyo/machine-database: its commit and date, and the entries sorted by id.

/// The database's commit.
pub(super) const COMMIT: &str = "e8c992ac867a1e840a3c000cd865a1a6f466b230";

/// The day of the commit (ISO 8601).
pub(super) const DATE: &str = "2026-12-17";

/// `(id, text)` of every entry, sorted by id.
#[rustfmt::skip]
pub(super) const ENTRIES: &[(&str, &str)] = &[
    ("atomstack-a10-pro-v2", include_str!("../../data/machine-database/data/machines/atomstack-a10-pro-v2.toml")),
    ("atomstack-a5-pro", include_str!("../../data/machine-database/data/machines/atomstack-a5-pro.toml")),
    ("atomstack-x20-pro", include_str!("../../data/machine-database/data/machines/atomstack-x20-pro.toml")),
    ("bulkman3d-queenbee-pro", include_str!("../../data/machine-database/data/machines/bulkman3d-queenbee-pro.toml")),
    ("carbide3d-nomad-3", include_str!("../../data/machine-database/data/machines/carbide3d-nomad-3.toml")),
    ("carbide3d-shapeoko-4-standard", include_str!("../../data/machine-database/data/machines/carbide3d-shapeoko-4-standard.toml")),
    ("carbide3d-shapeoko-4-xl", include_str!("../../data/machine-database/data/machines/carbide3d-shapeoko-4-xl.toml")),
    ("carbide3d-shapeoko-4-xxl", include_str!("../../data/machine-database/data/machines/carbide3d-shapeoko-4-xxl.toml")),
    ("carbide3d-shapeoko-5-pro-2x2", include_str!("../../data/machine-database/data/machines/carbide3d-shapeoko-5-pro-2x2.toml")),
    ("carbide3d-shapeoko-5-pro-4x2", include_str!("../../data/machine-database/data/machines/carbide3d-shapeoko-5-pro-4x2.toml")),
    ("carbide3d-shapeoko-5-pro-4x4", include_str!("../../data/machine-database/data/machines/carbide3d-shapeoko-5-pro-4x4.toml")),
    ("comgrow-z1", include_str!("../../data/machine-database/data/machines/comgrow-z1.toml")),
    ("creality-falcon-10w", include_str!("../../data/machine-database/data/machines/creality-falcon-10w.toml")),
    ("creality-falcon2-12w", include_str!("../../data/machine-database/data/machines/creality-falcon2-12w.toml")),
    ("creality-falcon2-22w", include_str!("../../data/machine-database/data/machines/creality-falcon2-22w.toml")),
    ("creality-falcon2-40w", include_str!("../../data/machine-database/data/machines/creality-falcon2-40w.toml")),
    ("foxalien-4040-xe", include_str!("../../data/machine-database/data/machines/foxalien-4040-xe.toml")),
    ("foxalien-masuter-pro", include_str!("../../data/machine-database/data/machines/foxalien-masuter-pro.toml")),
    ("longer-ray5-10w", include_str!("../../data/machine-database/data/machines/longer-ray5-10w.toml")),
    ("longer-ray5-20w", include_str!("../../data/machine-database/data/machines/longer-ray5-20w.toml")),
    ("neje-master-2s-max", include_str!("../../data/machine-database/data/machines/neje-master-2s-max.toml")),
    ("onefinity-elite-foreman", include_str!("../../data/machine-database/data/machines/onefinity-elite-foreman.toml")),
    ("onefinity-elite-journeyman", include_str!("../../data/machine-database/data/machines/onefinity-elite-journeyman.toml")),
    ("onefinity-elite-woodworker", include_str!("../../data/machine-database/data/machines/onefinity-elite-woodworker.toml")),
    ("onefinity-foreman", include_str!("../../data/machine-database/data/machines/onefinity-foreman.toml")),
    ("onefinity-journeyman", include_str!("../../data/machine-database/data/machines/onefinity-journeyman.toml")),
    ("onefinity-woodworker", include_str!("../../data/machine-database/data/machines/onefinity-woodworker.toml")),
    ("ortur-laser-master-2-pro-s2", include_str!("../../data/machine-database/data/machines/ortur-laser-master-2-pro-s2.toml")),
    ("ortur-laser-master-3", include_str!("../../data/machine-database/data/machines/ortur-laser-master-3.toml")),
    ("sainsmart-genmitsu-3018-pro", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-3018-pro.toml")),
    ("sainsmart-genmitsu-3018-prover-v2", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-3018-prover-v2.toml")),
    ("sainsmart-genmitsu-3020-pro-max", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-3020-pro-max.toml")),
    ("sainsmart-genmitsu-3020-pro-max-v2", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-3020-pro-max-v2.toml")),
    ("sainsmart-genmitsu-4040-pro", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-4040-pro.toml")),
    ("sainsmart-genmitsu-proverxl-4030", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-proverxl-4030.toml")),
    ("sainsmart-genmitsu-proverxl-4030-v2", include_str!("../../data/machine-database/data/machines/sainsmart-genmitsu-proverxl-4030-v2.toml")),
    ("sculpfun-s10", include_str!("../../data/machine-database/data/machines/sculpfun-s10.toml")),
    ("sculpfun-s30", include_str!("../../data/machine-database/data/machines/sculpfun-s30.toml")),
    ("sculpfun-s30-pro", include_str!("../../data/machine-database/data/machines/sculpfun-s30-pro.toml")),
    ("sculpfun-s30-ultra", include_str!("../../data/machine-database/data/machines/sculpfun-s30-ultra.toml")),
    ("sculpfun-s9", include_str!("../../data/machine-database/data/machines/sculpfun-s9.toml")),
    ("sienci-altmill-2x4", include_str!("../../data/machine-database/data/machines/sienci-altmill-2x4.toml")),
    ("sienci-altmill-4x4", include_str!("../../data/machine-database/data/machines/sienci-altmill-4x4.toml")),
    ("sienci-altmill-4x8", include_str!("../../data/machine-database/data/machines/sienci-altmill-4x8.toml")),
    ("sienci-longmill-mk2-12x30", include_str!("../../data/machine-database/data/machines/sienci-longmill-mk2-12x30.toml")),
    ("sienci-longmill-mk2-30x30", include_str!("../../data/machine-database/data/machines/sienci-longmill-mk2-30x30.toml")),
    ("sienci-longmill-mk2-48x30", include_str!("../../data/machine-database/data/machines/sienci-longmill-mk2-48x30.toml")),
    ("twotrees-ts2", include_str!("../../data/machine-database/data/machines/twotrees-ts2.toml")),
    ("twotrees-ttc450", include_str!("../../data/machine-database/data/machines/twotrees-ttc450.toml")),
    ("twotrees-tts-55-pro", include_str!("../../data/machine-database/data/machines/twotrees-tts-55-pro.toml")),
    ("unclephil-volksfraese-vf1", include_str!("../../data/machine-database/data/machines/unclephil-volksfraese-vf1.toml")),
    ("xtool-d1-pro", include_str!("../../data/machine-database/data/machines/xtool-d1-pro.toml")),
    ("xtool-s1", include_str!("../../data/machine-database/data/machines/xtool-s1.toml")),
];
