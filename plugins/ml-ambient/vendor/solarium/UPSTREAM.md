# SOLARIUM-23A sound engine

The DSP, parameter definitions, factory programs and native engine tests in this
directory are from [SOLARIUM-23A](https://github.com/swtdr34mz-afk/SOLARIUM-23A)
by swtdr34mz, revision `f66aa9b821f11eab05ad0d7bec4213c84e8e9171`.
Copyright © 2026 swtdr34mz. See the accompanying Mozilla Public License 2.0.
ML Ambient's Rust editor at `../../src/view.rs` adapts the original
`src/PluginEditor.cpp` and `src/ui/Sections.cpp` panel layout, with the same
control groupings and its own ML Studio colors. That editor source is provided
under MPL 2.0. ML Ambient has its own CLAP identity and project format.
The port accepts ML Studio's full tempo range and clears the pending DSP block
when silencing the instrument.
