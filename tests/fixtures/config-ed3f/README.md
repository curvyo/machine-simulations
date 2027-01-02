The `atc-router` of spec ed3f as it was before spec zr2q part B gave the shipped one a macro, a setter and `change_time_s = 0`: a
magazine with an 8 s change time and no macro. Tests of the ed3f magazine, its change wait and the remembered slots lay it over a
copy of `config/` (`machsim-server/tests/all/support.rs: config_with_ed3f_atc`), and the tests of the core's tool-change modes on a
magazine without macro (criterion 8) use it too.

With `tools/atc-tools.toml` and `materials/pine.toml` (copies) it is a config folder of its own, which the screenshot test
`ed3f_c29_*` of the app reads (the 8 s wait is what it draws).
