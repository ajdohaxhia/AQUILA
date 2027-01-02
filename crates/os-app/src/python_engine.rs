// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A private Python for the work that AQUILA cannot do by itself yet: it is downloaded when somebody asks for it, checked, and kept in a
//! folder of its own. Nothing here runs on the thread of the interface or of the audio.
use crate::model_file::{check, io};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;

pub(crate) fn python(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) {
        "environment/Scripts/python.exe"
    } else {
        "environment/bin/python"
    })
}

pub(crate) fn command(exe: &Path, root: &Path) -> Command {
    let mut c = Command::new(exe);
    c.current_dir(root)
        .env("UV_PYTHON_INSTALL_DIR", root.join("python"))
        .env("UV_NO_CACHE", "1")
        .env("UV_PYTHON_PREFERENCE", "only-managed")
        .env("UV_NO_CONFIG", "1")
        .env("PYTHONNOUSERSITE", "1")
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .env("TORCH_HOME", root.join("torch"))
        .env("OMP_NUM_THREADS", "4");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}

/// Runs `c` to its end, its words kept in `setup.log`. It stops with everything that it has begun when `stop` is set.
pub(crate) fn run(mut c: Command, root: &Path, stop: &AtomicBool) -> Result<()> {
    check(stop)?;
    const LOG_LIMIT: u64 = 2 * 1024 * 1024;
    let path = root.join("setup.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() >= LOG_LIMIT / 2) {
        // Keep one bounded previous log. Discard an oversized log from an older build.
        let old = root.join("setup.previous.log");
        let _ = fs::remove_file(&old);
        if fs::metadata(&path).is_ok_and(|m| m.len() <= LOG_LIMIT) {
            io(fs::rename(&path, old))?;
        } else {
            io(fs::remove_file(&path))?;
        }
    }
    let log = io(fs::OpenOptions::new().create(true).append(true).open(path))?;
    let remaining = LOG_LIMIT.saturating_sub(io(log.metadata())?.len());
    let (reader, writer) = io(std::io::pipe())?;
    c.stdout(Stdio::from(io(writer.try_clone())?)).stderr(Stdio::from(writer)).stdin(Stdio::null());
    let mut child = io(c.spawn())?;
    drop(c); // Close the parent's pipe writers before draining the child.
    let output = std::thread::spawn(move || {
        let mut reader = reader.take(remaining);
        let mut log = std::io::BufWriter::new(log);
        let _ = std::io::copy(&mut reader, &mut log);
        let _ = log.flush();
        let _ = std::io::copy(&mut reader.into_inner(), &mut std::io::sink());
    });
    #[cfg(windows)]
    let _guard = crate::plugin_previews::ProcessGroup::attach(&child);
    loop {
        if check(stop).is_err() {
            #[cfg(windows)]
            {
                let mut kill = command(Path::new("taskkill.exe"), root);
                let _ = kill
                    .args(["/PID", &child.id().to_string(), "/T", "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            #[cfg(unix)]
            {
                let _ = Command::new("kill")
                    .args(["-TERM", "--", &format!("-{}", child.id())])
                    .status();
            }
            let _ = child.kill();
            let _ = child.wait();
            let _ = output.join();
            return Err("Cancelled".into());
        }
        if let Some(status) = io(child.try_wait())? {
            let _ = output.join();
            return if status.success() {
                Ok(())
            } else {
                Err("The engine could not finish this step. Check setup.log for details.".into())
            };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(crate) fn uv_asset() -> Result<(&'static str, &'static str)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok((
            "uv-x86_64-pc-windows-msvc.zip",
            "515dc53d7553f1357d0abc1f70acd921fbb9e30230b1d9a08737236daa6ee920",
        )),
        ("linux", "x86_64") => Ok((
            "uv-x86_64-unknown-linux-gnu.tar.gz",
            "2cf10babba653310606f8b49876cfb679928669e7ddaa1fb41fb00ce73e64f66",
        )),
        ("macos", "aarch64") => Ok((
            "uv-aarch64-apple-darwin.tar.gz",
            "dc098ff224d78ed418e121fd374f655949d2c7031a70f6f6604eaf016a130433",
        )),

        ("macos", "x86_64") => Ok((
            "uv-x86_64-apple-darwin.tar.gz",
            "58b1d4a25aa8ff99147c2550b33dcf730207fe7e0f9a0d5d36a1bbf36b845aca",
        )),
        _ => Err("This is not yet available for this system".into()),
    }
}

pub(crate) fn download_asset(
    url: &str,
    dest: &Path,
    expected: &str,
    stop: &AtomicBool,
    progress: impl Fn(u64, Option<u64>),
) -> Result<()> {
    check(stop)?;
    let response = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(30))
        .build()
        .get(url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let total = response
        .header("Content-Length")
        .and_then(|n| n.parse::<u64>().ok());
    let mut r = response.into_reader();
    let part = dest.with_extension("download");
    let mut out = io(fs::File::create(&part))?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut count = 0u64;
    let mut last = Instant::now();
    progress(0, total);
    loop {
        check(stop)?;
        let n = io(r.read(&mut buf))?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > 512 * 1024 * 1024 {
            return Err("Download exceeded the expected size".into());
        }
        io(out.write_all(&buf[..n]))?;
        hash.update(&buf[..n]);
        if last.elapsed() > Duration::from_millis(250) {
            progress(count, total);
            last = Instant::now();
        }
    }
    let actual = format!("{:x}", hash.finalize());
    if actual != expected {
        return Err("Download verification failed. Please try again.".into());
    }
    io(out.sync_all())?;
    drop(out);
    if dest.exists() {
        io(fs::remove_file(dest))?;
    }
    io(fs::rename(part, dest))?;
    progress(count, Some(count));
    Ok(())
}

pub(crate) fn bootstrap_python(
    root: &Path,
    (asset, hash): (&str, &str),
    stop: &AtomicBool,
    progress: impl Fn(&str, Option<(u64, u64)>),
) -> Result<PathBuf> {
    let archive = root.join(asset);
    let uv = root.join(if cfg!(windows) { "uv.exe" } else { "uv" });
    progress("Downloading the setup tool...", None);
    // Re-verify the bootstrap archive on each repair; never execute an unchecked download.
    download_asset(
        &format!("https://github.com/astral-sh/uv/releases/download/0.9.5/{asset}"),
        &archive,
        hash,
        stop,
        |done, total| progress("Downloading the setup tool...", total.map(|total| (done, total))),
    )?;
    if cfg!(windows) {
        let mut z =
            zip::ZipArchive::new(io(fs::File::open(&archive))?).map_err(|e| e.to_string())?;
        let mut member = z.by_name("uv.exe").map_err(|e| e.to_string())?;
        io(std::io::copy(&mut member, &mut io(fs::File::create(&uv))?))?;
    } else {
        let member = format!("{}/uv", asset.trim_end_matches(".tar.gz"));
        let mut c = command(Path::new("tar"), root);
        c.arg("-xzf")
            .arg(&archive)
            .arg("--strip-components=1")
            .arg(&member);
        run(c, root, stop)?;
    }
    let _ = fs::remove_file(&archive);
    progress("Downloading the private Python runtime...", None);
    let mut c = command(&uv, root);
    let python_version = if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "cpython-3.11.14-macos-x86_64-none"
    } else {
        "3.11.14"
    };
    c.args(["python", "install", python_version, "--no-bin"]);
    run(c, root, stop)?;
    if !python(root).is_file() {
        let mut c = command(&uv, root);
        c.args(["venv", "--python", python_version])
            .arg(root.join("environment"));
        run(c, root, stop)?;
    }
    Ok(uv)
}
