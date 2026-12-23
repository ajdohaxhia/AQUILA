use super::protocol::{self, N, Reply, Request};
use os_host::{HostedEffect, Plugin};
use std::{
    fs::File,
    io::{self, BufReader, BufWriter},
    os::windows::io::AsHandle,
    path::Path,
    sync::mpsc,
    time::Duration,
};

/// Duplicate the inherited output pipe before loading any vendor module. Route the
/// process's normal stdout elsewhere so plug-in log output cannot corrupt a reply.
fn reply_pipe() -> io::Result<File> {
    let pipe = File::from(io::stdout().as_handle().try_clone_to_owned()?);
    unsafe extern "C" {
        fn _dup2(source: i32, destination: i32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetStdHandle(kind: u32, handle: *mut std::ffi::c_void) -> i32;
        fn GetStdHandle(kind: u32) -> *mut std::ffi::c_void;
    }
    unsafe {
        _dup2(2, 1);
        SetStdHandle(-11i32 as u32, GetStdHandle(-12i32 as u32));
    }
    Ok(pipe)
}

fn dispatch(
    p: &mut os_vst3::Plugin,
    request: Request,
    data: Vec<u8>,
    rate: &mut u32,
) -> Result<(Reply, Vec<u8>), String> {
    let mut reply = Reply::default();
    let mut blob = Vec::new();
    let mut metadata = false;
    match request {
        Request::Info => metadata = true,
        Request::Activate(value) => {
            if !p.activate(value) {
                return Err("Could not activate isolated VST3".into());
            }
            *rate = value;
            metadata = true;
        }
        Request::Save => {
            p.idle();
            blob = p.save_state().ok_or("VST3 did not return its state")?;
        }
        Request::Load => {
            if !p.load_state(&data) {
                return Err("VST3 rejected its saved state".into());
            }
        }
        Request::Open(parent, scale) => {
            reply.size = Some(p.open_editor(parent as *mut _, scale)?);
        }
        Request::Close => p.close_editor(),
        Request::Resize(w, h) => reply.size = p.resize_editor(w, h),
        Request::Offline(on) => p.set_offline(on),
        Request::Reset => p.reset_fx(),
        Request::Set(id, value) => {
            if !p.set_param(id, value) {
                return Err("VST3 rejected the parameter change".into());
            }
        }
        Request::Text(id, value) => reply.text = p.param_text(id, value),
        Request::Poll(known) => {
            metadata = known != p.param_revision();
            reply.events = p.take_param_events();
        }
        Request::Audio {
            song,
            params,
            keyed,
            midi,
            capture_midi,
        } => {
            let count = if keyed { 4 } else { 2 };
            if data.len() != count * N * 4 {
                return Err("Invalid audio block size".into());
            }
            let mut channels = [[0f32; N]; 4];
            for (dst, bytes) in channels.iter_mut().flatten().zip(data.chunks_exact(4)) {
                *dst = f32::from_le_bytes(bytes.try_into().unwrap());
            }
            if let Some(song) = song {
                p.transport_fx(&song);
            }
            for (offset, index, value) in params {
                p.param_fx(offset, index, value);
            }
            for (offset, bytes) in midi.into_iter().take(1024).filter(|(offset, _)| *offset < N as u32) {
                p.route_midi_fx(os_engine::instrument::MidiEvent { offset, bytes });
            }
            p.set_midi_output_fx(capture_midi);
            let [l, r, kl, kr] = &mut channels;
            if keyed {
                p.process_fx_keyed(*rate, l, r, (kl, kr));
            } else {
                p.process_fx(*rate, l, r);
            }
            if capture_midi {
                p.take_midi_output_fx(&mut |event| {
                    if reply.midi.len() < 1024 && event.offset < N as u32 {
                        reply.midi.push((event.offset, event.bytes));
                    }
                });
            }
            blob.reserve_exact(2 * N * 4);
            for &sample in l.iter().chain(r.iter()) {
                blob.extend_from_slice(&sample.to_le_bytes());
            }
        }
    }
    if metadata {
        reply.params = Some(
            (0..p.param_count())
                .filter_map(|i| {
                    let info = p.param_info(i)?;
                    let value = p.param_value(info.id).unwrap_or(info.default);
                    Some((info, value))
                })
                .collect(),
        );
    }
    reply.latency = p.latency();
    reply.revision = p.param_revision();
    reply.editor = p.has_editor();
    reply.size = reply.size.or_else(|| p.editor_size());
    Ok((reply, blob))
}

fn serve(args: &[String]) -> Result<(), String> {
    let [path, id] = args else {
        return Err("Expected VST3 file and class".into());
    };
    let mut output = BufWriter::new(reply_pipe().map_err(|e| e.to_string())?);
    crate::device::init_thread();
    let module = os_vst3::Module::load(Path::new(path))?;
    let mut p = os_vst3::Plugin::new(&module, id)?;
    let (tx, rx) = mpsc::sync_channel(2);
    std::thread::spawn(move || {
        let mut input = BufReader::new(io::stdin().lock());
        while let Ok(packet) = protocol::read::<Request>(&mut input) {
            if tx.send(packet).is_err() {
                break;
            }
        }
    });
    let mut rate = 48000;
    let mut tick = std::time::Instant::now();
    loop {
        if tick.elapsed() >= Duration::from_millis(8) {
            crate::device::pump();
            p.idle();
            tick = std::time::Instant::now();
        }
        match rx.recv_timeout(Duration::from_millis(8)) {
            Ok((req, data)) => {
                let (reply, bytes) = dispatch(&mut p, req, data, &mut rate).unwrap_or_else(|e| {
                    (
                        Reply {
                            error: Some(e),
                            ..Default::default()
                        },
                        vec![],
                    )
                });
                protocol::write(&mut output, &reply, &bytes).map_err(|e| e.to_string())?;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    p.close_editor();
    Ok(())
}
pub(crate) fn run(args: &[String]) -> i32 {
    match serve(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("ML Studio isolated VST3: {e}");
            1
        }
    }
}
