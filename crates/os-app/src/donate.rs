// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Optional support link; opens the user's browser without initiating a payment.
pub const URL: &str = "https://paypal.me/michaellanemusic";

pub fn open() -> Result<(), String> { open_url(URL) }

pub fn open_url(address: &str) -> Result<(), String> {
    if cfg!(test) { return Ok(()); }
    #[cfg(windows)] {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let url: Vec<u16> = address.encode_utf16().chain(Some(0)).collect();
        let result = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), url.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
        if result as isize <= 32 { return Err(format!("Could not open your browser. Visit {address}")); }
    }
    #[cfg(not(windows))] {
        let command = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        std::process::Command::new(command).arg(address).spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}
<<<<<<< HEAD
||||||| 1e1823b5

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer,SigningKey};
    fn certificate(payload: serde_json::Value) -> (Vec<u8>,[u8;32]) {
        let key=SigningKey::from_bytes(&[37;32]); let payload=serde_json::to_vec(&payload).unwrap();
        let signed=serde_json::json!({"payload":URL_SAFE_NO_PAD.encode(&payload),"signature":URL_SAFE_NO_PAD.encode(key.sign(&payload).to_bytes())});
        (serde_json::to_vec(&signed).unwrap(),key.verifying_key().to_bytes())
    }
    fn entitlement()->serde_json::Value {serde_json::json!({"product":"ml-studio-supporter","version":1,"license":"0123456789abcdef0123456789abcdef","minimum_eur_cents":1000,"lifetime":true})}
    #[test]
    fn supporter_rejects_tampering_wrong_product_and_insufficient_payment() {
        let (bytes,key)=certificate(entitlement()); assert!(verify(&bytes,&key).is_ok()); assert!(verify(&bytes,&PUBLIC_KEY).is_err());
        for (field,value) in [("product",serde_json::json!("voicepilot")),("minimum_eur_cents",serde_json::json!(999)),("lifetime",serde_json::json!(false)),("version",serde_json::json!(2))] {
            let mut p=entitlement(); p[field]=value; let (bytes,key)=certificate(p); assert!(verify(&bytes,&key).is_err(),"{field}");
        }
        let mut signed:serde_json::Value=serde_json::from_slice(&bytes).unwrap();signed["payload"]=serde_json::json!(URL_SAFE_NO_PAD.encode(b"tampered"));
        assert!(verify(&serde_json::to_vec(&signed).unwrap(),&key).is_err());assert!(verify(&vec![b' ';MAX_SIZE as usize+1],&key).is_err());
    }
    #[test]
    fn supporter_import_persists_and_invalid_import_keeps_existing_activation() {
        let dir=std::env::temp_dir().join(format!("ml-supporter-test-{}",std::process::id()));fs::create_dir_all(&dir).unwrap();
        let source=dir.join("download.mlsupport");let target=dir.join("profile").join(FILE);
        let(bytes,key)=certificate(entitlement());fs::write(&source,&bytes).unwrap();install_at(&source,&target,&key).unwrap();
        assert!(verify(&read(&target).unwrap(),&key).is_ok());fs::write(&source,b"invalid").unwrap();assert!(install_at(&source,&target,&key).is_err());assert_eq!(read(&target).unwrap(),bytes);
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn supporter_php_certificate_is_accepted() {
        let Some(path)=std::env::var_os("ML_SUPPORTER_SERVER_FIXTURE") else {return};
        let fixture:serde_json::Value=serde_json::from_slice(&fs::read(path).unwrap()).unwrap();let hex=fixture["public_key"].as_str().unwrap();
        let key:Vec<u8>=(0..64).step_by(2).map(|i|u8::from_str_radix(&hex[i..i+2],16).unwrap()).collect();
        assert!(verify(&serde_json::to_vec(&fixture["certificate"]).unwrap(),&key.try_into().unwrap()).is_ok());
    }
    #[test]
    fn supporter_prompt_is_dismissible_deduplicated_and_suppressed_after_activation() {
        use crate::dialog::{Answer,Body,Reply,Then};
        set_active(false);let mut app=crate::app::App::new(None);app.state.dialogs.clear();prompt(&mut app);prompt(&mut app);assert_eq!(app.state.dialogs.len(),1);
        let Body::Msg(ref msg)=app.state.dialogs[0].body else {panic!("prompt")};assert_eq!(msg.then,Then::SupporterPrompt);
        app.state.dialogs.clear();app.dialog_done(Then::SupporterPrompt,Reply::Button(Answer::Cancel));assert!(app.state.dialogs.is_empty());
        set_active(true);prompt(&mut app);assert!(app.state.dialogs.is_empty());
        let mut c=os_ui::Canvas::new(1600,1000,1.0).unwrap();
        for hidden in [false,true] {app.state.toolbar.hidden=hidden;app.paint(&mut c,None);assert!(!app.hits.iter().any(|h|h.action==crate::app::Action::Donate));}
        set_active(false);
    }

    #[test]
    fn supporter_audio_export_only_prompts_on_success_and_keeps_the_file() {
        use crate::dialog::{Body,Then};
        let mut app=crate::app::App::new(None);app.state.dialogs.clear();app.state.project=crate::app::test_project();
        let path=std::env::temp_dir().join(format!("ml-supporter-export-{}.wav",std::process::id()));
        let run=|app:&mut crate::app::App, p:&Path|{
            app.export=Some((p.display().to_string(),0.0));
            app.transport.export(&app.state.project,os_engine::PlayMode::Pattern(1),44100,crate::export::Job::wav(p));
            let start=std::time::Instant::now();
            while app.export.is_some() {app.export_tick();assert!(start.elapsed().as_secs()<30);std::thread::sleep(std::time::Duration::from_millis(5));}
        };
        set_active(false);run(&mut app,&path);assert!(path.is_file());
        assert!(app.state.dialogs.iter().any(|m|matches!(&m.body,Body::Msg(msg) if msg.then==Then::SupporterPrompt)));
        app.state.dialogs.clear();set_active(true);run(&mut app,&path);assert!(app.state.dialogs.is_empty());
        set_active(false);run(&mut app,&path.join("cannot-write-inside-a-file.wav"));assert!(app.state.dialogs.is_empty());
        fs::remove_file(path).unwrap();
    }
}
=======

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer,SigningKey};
    fn certificate(payload: serde_json::Value) -> (Vec<u8>,[u8;32]) {
        let key=SigningKey::from_bytes(&[37;32]); let payload=serde_json::to_vec(&payload).unwrap();
        let signed=serde_json::json!({"payload":URL_SAFE_NO_PAD.encode(&payload),"signature":URL_SAFE_NO_PAD.encode(key.sign(&payload).to_bytes())});
        (serde_json::to_vec(&signed).unwrap(),key.verifying_key().to_bytes())
    }
    fn entitlement()->serde_json::Value {serde_json::json!({"product":"ml-studio-supporter","version":1,"license":"0123456789abcdef0123456789abcdef","minimum_eur_cents":1000,"lifetime":true})}
    #[test]
    fn supporter_rejects_tampering_wrong_product_and_insufficient_payment() {
        let (bytes,key)=certificate(entitlement()); assert!(verify(&bytes,&key).is_ok()); assert!(verify(&bytes,&PUBLIC_KEY).is_err());
        for (field,value) in [("product",serde_json::json!("voicepilot")),("minimum_eur_cents",serde_json::json!(999)),("lifetime",serde_json::json!(false)),("version",serde_json::json!(2))] {
            let mut p=entitlement(); p[field]=value; let (bytes,key)=certificate(p); assert!(verify(&bytes,&key).is_err(),"{field}");
        }
        let mut signed:serde_json::Value=serde_json::from_slice(&bytes).unwrap();signed["payload"]=serde_json::json!(URL_SAFE_NO_PAD.encode(b"tampered"));
        assert!(verify(&serde_json::to_vec(&signed).unwrap(),&key).is_err());assert!(verify(&vec![b' ';MAX_SIZE as usize+1],&key).is_err());
    }
    #[test]
    fn supporter_import_persists_and_invalid_import_keeps_existing_activation() {
        let dir=std::env::temp_dir().join(format!("ml-supporter-test-{}",std::process::id()));fs::create_dir_all(&dir).unwrap();
        let source=dir.join("download.mlsupport");let target=dir.join("profile").join(FILE);
        let(bytes,key)=certificate(entitlement());fs::write(&source,&bytes).unwrap();install_at(&source,&target,&key).unwrap();
        assert!(verify(&read(&target).unwrap(),&key).is_ok());fs::write(&source,b"invalid").unwrap();assert!(install_at(&source,&target,&key).is_err());assert_eq!(read(&target).unwrap(),bytes);
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn supporter_php_certificate_is_accepted() {
        let Some(path)=std::env::var_os("ML_SUPPORTER_SERVER_FIXTURE") else {return};
        let fixture:serde_json::Value=serde_json::from_slice(&fs::read(path).unwrap()).unwrap();let hex=fixture["public_key"].as_str().unwrap();
        let key:Vec<u8>=(0..64).step_by(2).map(|i|u8::from_str_radix(&hex[i..i+2],16).unwrap()).collect();
        assert!(verify(&serde_json::to_vec(&fixture["certificate"]).unwrap(),&key.try_into().unwrap()).is_ok());
    }
    #[test]
    fn supporter_prompt_is_dismissible_deduplicated_and_suppressed_after_activation() {
        use crate::dialog::{Answer,Body,Reply,Then};
        set_active(false);let mut app=crate::app::App::new(None);app.state.dialogs.clear();prompt(&mut app);prompt(&mut app);assert_eq!(app.state.dialogs.len(),1);
        let Body::Msg(ref msg)=app.state.dialogs[0].body else {panic!("prompt")};assert_eq!(msg.then,Then::SupporterPrompt);
        app.state.dialogs.clear();app.dialog_done(Then::SupporterPrompt,Reply::Button(Answer::Cancel));assert!(app.state.dialogs.is_empty());
        set_active(true);prompt(&mut app);assert!(app.state.dialogs.is_empty());
        let mut c=os_ui::Canvas::new(1600,1000,1.0).unwrap();
        for hidden in [false,true] {app.state.toolbar.hidden=hidden;app.paint(&mut c,None);assert!(!app.hits.iter().any(|h|h.action==crate::app::Action::Donate));}
        set_active(false);
    }

    #[test]
    fn supporter_audio_export_only_prompts_on_success_and_keeps_the_file() {
        use crate::dialog::{Body,Then};
        let mut app=crate::app::App::new(None);app.state.dialogs.clear();app.state.project=crate::app::test_project();
        let path=std::env::temp_dir().join(format!("ml-supporter-export-{}.wav",std::process::id()));
        let run=|app:&mut crate::app::App, p:&Path|{
            app.export=Some((p.display().to_string(),0.0));
            app.transport.export(&app.state.project,os_engine::PlayMode::Pattern(1),44100,crate::export::Job::wav(p));
            let start=std::time::Instant::now();
            while app.export.is_some() {app.export_tick();assert!(start.elapsed().as_secs()<30);std::thread::sleep(std::time::Duration::from_millis(5));}
        };
        set_active(false);run(&mut app,&path);assert!(path.is_file());
        assert!(app.state.dialogs.iter().any(|m|matches!(&m.body,Body::Msg(msg) if msg.then==Then::SupporterPrompt)));
        let supported = path.with_extension("supported.wav");
        app.state.dialogs.clear();set_active(true);run(&mut app,&supported);assert!(app.state.dialogs.is_empty());
        assert!(supported.is_file());
        set_active(false);run(&mut app,&path.join("cannot-write-inside-a-file.wav"));assert!(app.state.dialogs.is_empty());
        fs::remove_file(path).unwrap();
        fs::remove_file(supported).unwrap();
    }
}
>>>>>>> ml-new
