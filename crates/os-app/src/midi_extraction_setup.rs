// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Optional, versioned local Dettato runtime. The app never installs packages into system Python.
use crate::model_file::check;
use crate::python_engine::{bootstrap_python, command, download_asset, python, run};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub(crate) type Result<T> = std::result::Result<T, String>;
const REVISION: &str = "dettato-2.0.1-cpu-1";
const RUNNER: &str = include_str!("midi_extraction_worker.py");

const WHEEL: Asset = Asset {
    url: "https://files.pythonhosted.org/packages/61/1c/6d9b409d8ae772a7c9d93a58a56dd9451c768ec6964b71c26acff3be016f/dettato-2.0.1-py3-none-any.whl",
    file: "dettato-2.0.1-py3-none-any.whl",
    sha: "389b458f14de715bd8c3850764c80f84338062c20934529bb4e7ae89453cf6ef",
};

struct Asset {
    url: &'static str,
    file: &'static str,
    sha: &'static str,
}

struct Model {
    repo: &'static str,
    commit: &'static str,
    config: &'static str,
    weights: &'static str,
    bytes: u64,
}

// Published by KobiMusic under Apache-2.0. Pin the JSON configs as well as the safetensors.
// Provenance and training-data details are in the linked upstream model cards in the User Guide.
const MODELS: [Model; 4] = [
    Model {
        repo: "dettato",
        commit: "a0d1e354d282c4ed458b83b287065587979b053e",
        config: "d56621d0485d9372c96a5a49279217bed7848b3a6c0290af44caf9f63facb0ff",
        weights: "696d22c5341c6e3df1bdb5670cb7945b65aa36f06811dfa5dfe73dc06cd53be5",
        bytes: 61_227_952,
    },
    Model {
        repo: "dettato-evidence",
        commit: "5633f28ee330a48bc31bdd3f9f98bb1a71206141",
        config: "5052292c6442556ffc86a849842b227f8a78a31580caa69b63057b2462c769cd",
        weights: "25f06767a6ad72a9d409701b11ae500bd54622b3d7ddde8dd51152a148a3833a",
        bytes: 19_731_388,
    },
    Model {
        repo: "dettato-grouper",
        commit: "5a94cea2329f53228d7bcf1fd6a9f8d9778cc75b",
        config: "025e37426753b3b6b648d905d004bad94d4bce49f81511d7125fc37dd468e667",
        weights: "4d46f18dc59201d4392b5ee31a3e0640ea89268cf1fa7b8b087dcd910193e07c",
        bytes: 11_603_972,
    },
    Model {
        repo: "dettato-drums",
        commit: "97801f2328e32e4c87b12586aa81121f62cacacb",
        config: "99e1e546a015c9527cde1e58d52e0a6f00ba41f375c685604abd54dd4a0b61e2",
        weights: "fbdf6243f721dc2e445270671a9361104028d331b6b9d4641ce24102cdef9613",
        bytes: 20_195_244,
    },
];

fn intel_mac() -> bool {
    cfg!(all(target_os = "macos", target_arch = "x86_64"))
}

fn torch() -> Result<Asset> {
    let asset = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Asset {
            url: "https://download-r2.pytorch.org/whl/cpu/torch-2.5.1%2Bcpu-cp311-cp311-win_amd64.whl",
            file: "torch-2.5.1+cpu-cp311-cp311-win_amd64.whl",
            sha: "81531d4d5ca74163dc9574b87396531e546a60cceb6253303c7db6a21e867fdf",
        },
        ("linux", "x86_64") => Asset {
            url: "https://download-r2.pytorch.org/whl/cpu/torch-2.5.1%2Bcpu-cp311-cp311-linux_x86_64.whl",
            file: "torch-2.5.1+cpu-cp311-cp311-linux_x86_64.whl",
            sha: "07d7c9e069123d5af08b0cf0013d74f680b2d8be7d9e2cf561a52c90c55d9409",
        },
        ("macos", "aarch64") => Asset {
            url: "https://files.pythonhosted.org/packages/d0/db/5d9cbfbc7968d79c5c09a0bc0bc3735da079f2fd07cc10498a62b320a480/torch-2.5.1-cp311-none-macosx_11_0_arm64.whl",
            file: "torch-2.5.1-cp311-none-macosx_11_0_arm64.whl",
            sha: "31f8c39660962f9ae4eeec995e3049b5492eb7360dd4f07377658ef4d728fa4c",
        },
        ("macos", "x86_64") => Asset {
            url: "https://files.pythonhosted.org/packages/3f/14/e105b8ef6d324e789c1589e95cb0ab63f3e07c2216d68b1178b7c21b7d2a/torch-2.2.2-cp311-none-macosx_10_9_x86_64.whl",
            file: "torch-2.2.2-cp311-none-macosx_10_9_x86_64.whl",
            sha: "95b9b44f3bcebd8b6cd8d37ec802048c872d9c567ba52c894bba90863a439059",
        },
        _ => return Err("MIDI extraction is unavailable on this system.".into()),
    };
    Ok(asset)
}

pub(crate) fn root() -> Result<PathBuf> {
    torch()?;
    Ok(os_paths::user_dir()
        .ok_or("No user data folder")?
        .join("MIDI extraction")
        .join(REVISION))
}

pub(crate) fn ready(root: &Path) -> bool {
    python(root).is_file()
        && fs::read_to_string(root.join("ready.txt")).is_ok_and(|version| version == REVISION)
        && MODELS.iter().all(|model| {
            let dir = root.join("models").join(model.repo);
            dir.join("config.json").is_file()
                && fs::metadata(dir.join("model.safetensors"))
                    .is_ok_and(|file| file.len() == model.bytes)
        })
}

fn ensure_asset(
    url: &str,
    path: &Path,
    sha: &str,
    stop: &AtomicBool,
    progress: impl Fn(u64, Option<u64>),
) -> Result<()> {
    check(stop)?;
    if let Ok(mut file) = fs::File::open(path) {
        let mut hash = Sha256::new();
        if let Ok(count) = io::copy(&mut file, &mut hash)
            && format!("{:x}", hash.finalize()) == sha
        {
            progress(count, Some(count));
            return Ok(());
        }
    }
    download_asset(url, path, sha, stop, progress)
}

pub(crate) fn prepare(
    root: &Path,
    allow_install: bool,
    stop: &AtomicBool,
    progress: &impl Fn(&str, Option<(u64, u64)>),
) -> Result<fs::File> {
    check(stop)?;
    fs::create_dir_all(root).map_err(error)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("runtime.lock"))
        .map_err(error)?;
    lock.try_lock().map_err(|_| {
        "MIDI extraction is already running in another AQUILA window.".to_string()
    })?;
    fs::write(root.join("extract.py"), RUNNER).map_err(error)?;
    if ready(root) {
        return Ok(lock);
    }
    if !allow_install {
        return Err(
            "The MIDI extraction engine needs repair. Choose Extract MIDI again to set it up."
                .into(),
        );
    }
    // An interrupted installation can resume from its verified model files.
    let marker = root.join("ready.txt");
    if marker.exists() {
        fs::remove_file(&marker).map_err(error)?;
    }
    let uv = if intel_mac() {
        (
            "uv-x86_64-apple-darwin.tar.gz",
            "58b1d4a25aa8ff99147c2550b33dcf730207fe7e0f9a0d5d36a1bbf36b845aca",
        )
    } else {
        crate::python_engine::uv_asset()?
    };
    let uv = bootstrap_python(root, uv, stop, progress)?;
    let torch = torch()?;
    let torch_path = root.join(torch.file);
    let wheel_path = root.join(WHEEL.file);
    ensure_asset(torch.url, &torch_path, torch.sha, stop, |done, total| {
        progress(
            "Downloading the CPU audio runtime...",
            total.map(|size| (done, size)),
        );
    })?;
    ensure_asset(WHEEL.url, &wheel_path, WHEEL.sha, stop, |done, total| {
        progress(
            "Downloading the transcription engine...",
            total.map(|size| (done, size)),
        );
    })?;
    fs::write(
        root.join("constraints.txt"),
        include_str!("midi_extraction_constraints.txt"),
    )
    .map_err(error)?;
    progress("Installing the private MIDI extraction runtime...", None);
    let mut installer = command(&uv, root);
    installer
        .args(["pip", "install", "--python"])
        .arg(python(root))
        .args([
            "--index-url",
            "https://pypi.org/simple",
            "--constraint",
            "constraints.txt",
            "--no-sources",
        ])
        .arg(&torch_path)
        .arg(&wheel_path);
    run(installer, root, stop)?;
    for wheel in [torch_path, wheel_path] {
        let _ = fs::remove_file(wheel);
    }
    let mut received = 0;
    let total = MODELS.iter().map(|m| m.bytes).sum();
    for (index, model) in MODELS.iter().enumerate() {
        let dir = root.join("models").join(model.repo);
        fs::create_dir_all(&dir).map_err(error)?;
        let url = format!(
            "https://huggingface.co/kobimusic/{}/resolve/{}",
            model.repo, model.commit
        );
        let label = format!(
            "Downloading Dettato models ({}/{})...",
            index + 1,
            MODELS.len()
        );
        progress(&label, Some((received, total)));
        ensure_asset(
            &format!("{url}/config.json"),
            &dir.join("config.json"),
            model.config,
            stop,
            |_, _| {},
        )?;
        ensure_asset(
            &format!("{url}/model.safetensors"),
            &dir.join("model.safetensors"),
            model.weights,
            stop,
            |done, _| progress(&label, Some((received + done, total))),
        )?;
        received += model.bytes;
    }
    progress("Checking the installed MIDI extraction engine...", None);
    let mut check_runtime = worker(root);
    check_runtime.arg("--check");
    run(check_runtime, root, stop)?;
    check(stop)?;
    fs::write(&marker, REVISION).map_err(error)?;
    Ok(lock)
}

pub(crate) fn worker(root: &Path) -> std::process::Command {
    let mut worker = command(&python(root), root);
    worker
        .arg("-I")
        .arg(root.join("extract.py"))
        .env("DETTATO_WEIGHTS", root.join("models"))
        .env("HF_HUB_OFFLINE", "1")
        .env("HF_HUB_DISABLE_TELEMETRY", "1");
    worker
}

pub(crate) fn error(error: io::Error) -> String {
    error.to_string()
}
