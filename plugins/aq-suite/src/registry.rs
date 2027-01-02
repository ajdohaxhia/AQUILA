// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Registry of the implemented AQ plugins: one place the app integration, preset export, screenshot runner and
//! audits consult. Owned by the Architect & Integrator; plugin modules never edit it.

/// The macro keeps the two kinds apart so both generic wrapper families stay type-checked.
#[macro_export]
macro_rules! aq_registry {
    (
        fx: [ $( $fxmod:ident => $fxslug:literal ),* $(,)? ],
        inst: [ $( $instmod:ident => $instslug:literal ),* $(,)? ] $(,)?
    ) => {
        $(
            /// Linked CLAP entry for one AQ effect (no exported symbols; the host reads this table).
            #[allow(non_snake_case)]
            pub mod $fxmod {
                #[allow(unused_imports)]
                use super::*;
                ::os_plugkit::linked_clap_entry!($crate::AqFx<$crate::plugins::$fxmod::Plugin>);
            }
        )*
        $(
            /// Linked CLAP entry for one AQ instrument.
            #[allow(non_snake_case)]
            pub mod $instmod {
                #[allow(unused_imports)]
                use super::*;
                ::os_plugkit::linked_clap_entry!($crate::AqInstrument<$crate::plugins::$instmod::Plugin>);
            }
        )*

        /// The linked CLAP entry tables for the active AQ effects, in catalog order (matches the AQ tail of
        /// `LINKED_EFFECTS`).
        pub fn effect_entries() -> Vec<(&'static str, *const ::std::ffi::c_void)> {
            let mut v: Vec<(&'static str, *const ::std::ffi::c_void)> = Vec::new();
            $(
                v.push((
                    <$crate::plugins::$fxmod::Plugin as $crate::AqPluginMeta>::SPEC.name,
                    &$fxmod::LINKED_CLAP_ENTRY as *const _ as *const ::std::ffi::c_void,
                ));
            )*
            v
        }

        /// The linked CLAP entry tables for the active AQ instruments, in catalog order (matches the AQ tail of
        /// `LINKED_INSTRUMENTS`).
        pub fn instrument_entries() -> Vec<(&'static str, *const ::std::ffi::c_void)> {
            let mut v: Vec<(&'static str, *const ::std::ffi::c_void)> = Vec::new();
            $(
                v.push((
                    <$crate::plugins::$instmod::Plugin as $crate::AqPluginMeta>::SPEC.name,
                    &$instmod::LINKED_CLAP_ENTRY as *const _ as *const ::std::ffi::c_void,
                ));
            )*
            v
        }

        /// Slugs and kinds of every implemented plugin, in catalog order.
        pub fn active() -> Vec<(&'static str, &'static str)> {
            let mut v: Vec<(&'static str, &'static str)> = Vec::new();
            $( v.push(($fxslug, "fx")); )*
            $( v.push(($instslug, "instrument")); )*
            v
        }

        /// For every plug-in: its window painted in part after one change at a time, against the same painted whole.
        #[doc(hidden)]
        pub fn repaint_checks() -> Vec<fn() -> Vec<String>> {
            let mut v: Vec<fn() -> Vec<String>> = Vec::new();
            $( v.push($crate::shots::repaints_fx::<$crate::plugins::$fxmod::Plugin>); )*
            $( v.push($crate::shots::repaints_inst::<$crate::plugins::$instmod::Plugin>); )*
            v
        }

        /// For every plug-in: its slug, and its tour looked at step by step ([`crate::shots::tour`]).
        #[doc(hidden)]
        #[allow(clippy::type_complexity)]
        pub fn tours() -> Vec<(&'static str, fn(Option<&std::path::Path>) -> Vec<String>)> {
            let mut v: Vec<(&'static str, fn(Option<&std::path::Path>) -> Vec<String>)> = Vec::new();
            $( v.push(($fxslug, $crate::shots::tour::<$crate::plugins::$fxmod::Plugin>)); )*
            $( v.push(($instslug, $crate::shots::tour::<$crate::plugins::$instmod::Plugin>)); )*
            v
        }

        /// Run the real-DSP screenshot renderer for one plugin (or all when `only` is None).
        pub fn render_shots(out: &std::path::Path, only: Option<&str>) -> Vec<String> {
            let mut issues = Vec::new();
            $(
                if only.is_none() || only == Some($fxslug) {
                    issues.extend($crate::shots::shots_fx::<$crate::plugins::$fxmod::Plugin>(out));
                }
            )*
            $(
                if only.is_none() || only == Some($instslug) {
                    issues.extend($crate::shots::shots_inst::<$crate::plugins::$instmod::Plugin>(out));
                }
            )*
            issues
        }

        /// Write all factory `.ospreset` files for the implemented plugins (used by `AQ_WRITE_PRESETS=1`).
        pub fn write_factory_presets() -> Result<usize, String> {
            let mut total = 0usize;
            $(
                total += $crate::presets::write_files(
                    <$crate::plugins::$fxmod::Plugin as $crate::AqPluginMeta>::SPEC.def,
                    <$crate::plugins::$fxmod::Plugin as $crate::AqPluginMeta>::CLAP_ID,
                    <$crate::plugins::$fxmod::Plugin as $crate::AqPluginMeta>::PRESETS,
                )?;
            )*
            $(
                total += $crate::presets::write_files(
                    <$crate::plugins::$instmod::Plugin as $crate::AqPluginMeta>::SPEC.def,
                    <$crate::plugins::$instmod::Plugin as $crate::AqPluginMeta>::CLAP_ID,
                    <$crate::plugins::$instmod::Plugin as $crate::AqPluginMeta>::PRESETS,
                )?;
            )*
            Ok(total)
        }

        /// Check that every factory preset file on disk matches the authored tables exactly.
        pub fn check_factory_presets() -> Result<usize, String> {
            let mut total = 0usize;
            $(
                $crate::presets::check_files(
                    <$crate::plugins::$fxmod::Plugin as $crate::AqPluginMeta>::SPEC.def,
                    <$crate::plugins::$fxmod::Plugin as $crate::AqPluginMeta>::CLAP_ID,
                    <$crate::plugins::$fxmod::Plugin as $crate::AqPluginMeta>::PRESETS,
                )?;
                total += <$crate::plugins::$fxmod::Plugin as $crate::AqPluginMeta>::PRESETS.len();
            )*
            $(
                $crate::presets::check_files(
                    <$crate::plugins::$instmod::Plugin as $crate::AqPluginMeta>::SPEC.def,
                    <$crate::plugins::$instmod::Plugin as $crate::AqPluginMeta>::CLAP_ID,
                    <$crate::plugins::$instmod::Plugin as $crate::AqPluginMeta>::PRESETS,
                )?;
                total += <$crate::plugins::$instmod::Plugin as $crate::AqPluginMeta>::PRESETS.len();
            )*
            Ok(total)
        }
    };
}

// Implemented modules are registered here, in the order of `catalog.json`: the app lists them by it.
aq_registry! {
    fx: [
        aq_resonator => "aq-resonator",
        aq_dynamic_eq => "aq-dynamic-eq",
        aq_resonance => "aq-resonance",
        aq_multiband_comp => "aq-multiband-comp",
        aq_maximizer => "aq-maximizer",
        aq_analog_drive => "aq-analog-drive",
        aq_multi_echo => "aq-multi-echo",
        aq_lo_fi_box => "aq-lo-fi-box",
        aq_linear_eq => "aq-linear-eq",
        aq_tilt_eq => "aq-tilt-eq",
        aq_tube_program_eq => "aq-tube-program-eq",
        aq_console_eq => "aq-console-eq",
        aq_graphic_31 => "aq-graphic-31",
        aq_formant_filter => "aq-formant-filter",
        aq_tube_comp => "aq-tube-comp",
        aq_diode_comp => "aq-diode-comp",
        aq_expander => "aq-expander",
        aq_glue_vca => "aq-glue-vca",
        aq_clip_pro => "aq-clip-pro",
        aq_envelope_shaper => "aq-envelope-shaper",
        aq_loudness_rider => "aq-loudness-rider",
        aq_multiband_sat => "aq-multiband-sat",
        aq_preamp => "aq-preamp",
        aq_console_bus => "aq-console-bus",
        aq_reel_tape => "aq-reel-tape",
        aq_cassette => "aq-cassette",
        aq_vinyl => "aq-vinyl",
        aq_tube_warmth => "aq-tube-warmth",
        aq_bitcrush_pro => "aq-bitcrush-pro",
        aq_cabinet => "aq-cabinet",
        aq_sub_harm => "aq-sub-harm",
        aq_vintage_verb => "aq-vintage-verb",
        aq_massive_space => "aq-massive-space",
        aq_shimmer => "aq-shimmer",
        aq_plate => "aq-plate",
        aq_room_verb => "aq-room-verb",
        aq_spring => "aq-spring",
        aq_reverse_reverb => "aq-reverse-reverb",
        aq_crystal_echo => "aq-crystal-echo",
        aq_grain_delay => "aq-grain-delay",
        aq_tape_echo => "aq-tape-echo",
        aq_bbd_delay => "aq-bbd-delay",
        aq_formant_shifter => "aq-formant-shifter",
        aq_micro_width => "aq-micro-width",
        aq_sweep_filter => "aq-sweep-filter",
        aq_auto_pan => "aq-auto-pan",
        aq_ring_mod => "aq-ring-mod",
        aq_vibrato => "aq-vibrato",
        aq_tremolo => "aq-tremolo",
        aq_harmonizer => "aq-harmonizer",
        aq_stutter => "aq-stutter",
        aq_filter_bank => "aq-filter-bank",
        aq_midside => "aq-midside",
        aq_phase_align => "aq-phase-align",
        aq_sidechain_duck => "aq-sidechain-duck",
        aq_loudness_meter => "aq-loudness-meter",
        aq_spectrum_lab => "aq-spectrum-lab",
        aq_halftime => "aq-halftime",
        aq_beat_shaper => "aq-beat-shaper",
        aq_better => "aq-better",
    ],
    inst: [
        aq_grand_piano => "aq-grand-piano",
        aq_studio_drums => "aq-studio-drums",
        aq_electric_bass => "aq-electric-bass",
        aq_strings => "aq-strings",
        aq_workstation => "aq-workstation",
        aq_mello => "aq-mello",
        aq_wavetable => "aq-wavetable",
        aq_poly_analog => "aq-poly-analog",
        aq_club_synth => "aq-club-synth",
        aq_sub_bass => "aq-sub-bass",
        aq_lo_fi_keys => "aq-lo-fi-keys",
        aq_chord_synth => "aq-chord-synth",
        aq_upright => "aq-upright",
        aq_electric_piano => "aq-electric-piano",
        aq_toy_keys => "aq-toy-keys",
        aq_acoustic_bass => "aq-acoustic-bass",
        aq_acoustic_guitar => "aq-acoustic-guitar",
        aq_electric_guitar => "aq-electric-guitar",
        aq_orchestral_perc => "aq-orchestral-perc",
        aq_percussion => "aq-percussion",
        aq_brass => "aq-brass",
        aq_reed => "aq-reed",
        aq_world_winds => "aq-world-winds",
        aq_world_plucks => "aq-world-plucks",
        aq_choir => "aq-choir",
        aq_bowed => "aq-bowed",
        aq_modular => "aq-modular",
        aq_supersaw => "aq-supersaw",
        aq_atmos => "aq-atmos",
        aq_pad_machine => "aq-pad-machine",
        aq_fm_lab => "aq-fm-lab",
        aq_granular => "aq-granular",
        aq_additive => "aq-additive",
        aq_acid_bass => "aq-acid-bass",
    ],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_active_factory_preset_file_matches_and_is_complete() {
        if std::env::var_os("AQ_WRITE_PRESETS").is_some() {
            let n = write_factory_presets().expect("write AQ factory presets");
            assert!(n > 0);
        }
        let n = check_factory_presets().expect("AQ factory presets are in sync with the code");
        assert!(n >= active().len() * 8, "{n} factory presets for {} active plugins", active().len());
    }

    #[test]
    fn the_order_is_the_catalogues() {
        let catalog = include_str!("../catalog.json");
        for kind in ["fx", "instrument"] {
            let places: Vec<usize> = active().iter().filter(|(_, k)| *k == kind)
                .map(|(slug, _)| catalog.find(&format!("\"slug\": \"{}\"", slug.trim_start_matches("aq-"))).unwrap_or_else(|| panic!("{slug} is not in catalog.json")))
                .collect();
            assert!(places.windows(2).all(|w| w[0] < w[1]), "the {kind} list in registry.rs is not in the order of catalog.json");
        }
    }

    #[test]
    fn linked_entries_match_the_active_registry() {
        let fx = active().iter().filter(|(_, k)| *k == "fx").count();
        let inst = active().iter().filter(|(_, k)| *k == "instrument").count();
        assert_eq!(effect_entries().len(), fx);
        assert_eq!(instrument_entries().len(), inst);
        assert!(effect_entries().iter().all(|(name, e)| name.starts_with("AQ ") && !e.is_null()));
        assert!(instrument_entries().iter().all(|(name, e)| name.starts_with("AQ ") && !e.is_null()));
    }
}
