// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

type CatalogPicture = std::sync::Arc<(usize, usize, Vec<u32>)>;

fn catalog_picture(id: &str) -> Option<&'static CatalogPicture> {
    macro_rules! pictures {
        ($($id:literal),+ $(,)?) => {
            match id {
                $($id => {
                    static IMAGE: OnceLock<Option<CatalogPicture>> = OnceLock::new();
                    IMAGE.get_or_init(|| os_ui::Canvas::decode_png(include_bytes!(
                        concat!("../assets/plugin-catalog/", $id, ".png")
                    )).map(std::sync::Arc::new)).as_ref()
                },)+
                _ => None,
            }
        };
    }
    pictures!(
        "surge-xt", "dexed", "cardinal", "odin-2", "octasine",
        "dragonfly-hall", "dragonfly-room", "dragonfly-plate", "socalabs-mverb-2020", "socalabs-simple-verb",
        "chow-matrix", "socalabs-delay", "socalabs-sample-delay", "airwindows-tapedelay2", "airwindows-purestecho",
        "zl-equalizer-2", "zl-spectrum-equalizer", "chow-multitool", "socalabs-graphic-eq", "distrho-3bandeq",
        "zl-compressor", "socalabs-compressor", "socalabs-expander", "socalabs-gate", "airwindows-pressure5",
        "oxygen", "master-me", "socalabs-limiter", "airwindows-cliponly2", "airwindows-adclip8",
        "chow-tape-model", "byod", "chow-centaur", "socalabs-bitcrusher", "airwindows-totape8",
        "chow-phaser", "airwindows-chorusensemble", "airwindows-vibrato", "airwindows-flutter2", "distrho-pingpongpan",
        "zl-splitter", "socalabs-crossfeed", "socalabs-stereo-enhancer", "socalabs-stereo-processor", "airwindows-wider",
        "socalabs-oscilloscope", "socalabs-spectrum-analyzer", "socalabs-loudness", "socalabs-xyscope", "socalabs-correlation",
        "nova", "kotelnikov", "slickeq", "span", "msed",
        "youlean", "ott", "ivgi", "mjucjr", "dc1a",
        "tyrell", "zebralette3", "triplecheese", "noisemaker", "chorus",
        "reverb4", "filter2", "vocoder", "oldskoolverb", "boogex",
        "marvelgeq", "tubeamp", "podolski", "protoverb", "dimension",
        "tetraop", "ripplerx", "ob-xf", "crypt", "gate12",
        "filtr", "reevr", "airwindows-consolidated", "fb3", "fb02",
        "fury68", "paralogy", "sixtraq", "drumtraqs", "whispair",
        "charlatan3", "molotok",
    )
}
