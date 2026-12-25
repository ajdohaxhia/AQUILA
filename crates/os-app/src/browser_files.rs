// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Operating-system file actions from the Browser's sample menu.
use std::path::Path;

pub(crate) fn trash(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || !path.is_file() {
        return Err("This Browser item is not a local file".into());
    }
    #[cfg(windows)]
    {
        let path = path.to_owned();
        win::apartment(move || unsafe {
            use windows::Win32::{
                System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
                UI::Shell::*,
            };
            let wide = win::wide(&path);
            let item: IShellItem =
                SHCreateItemFromParsingName(windows::core::PCWSTR(wide.as_ptr()), None)?;
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO)?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()?;
            if op.GetAnyOperationsAborted()?.as_bool() {
                return Err(windows::core::Error::new(
                    windows::Win32::Foundation::E_ABORT,
                    "Move to Recycle Bin cancelled",
                ));
            }
            Ok(())
        })?;
    }
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "tell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)",
                "-e",
                "end run",
                "--",
            ])
            .arg(path)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("Could not move sample to Trash".into());
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let status = std::process::Command::new("gio")
            .args(["trash", "--"])
            .arg(path)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("Could not move sample to Trash".into());
        }
    }
    if path.exists() {
        return Err("The sample is still in its original folder".into());
    }
    Ok(())
}

#[cfg(windows)]
mod win {
    use std::{os::windows::ffi::OsStrExt, path::Path};
    use windows::Win32::System::Com::*;
    pub(super) fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }
    pub(super) fn with_item(
        path: &Path,
        action: impl FnOnce(*const windows::Win32::UI::Shell::Common::ITEMIDLIST) -> windows::core::Result<()>,
    ) -> Result<(), String> {
        use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::SHParseDisplayName};
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let wide = wide(&path);
        apartment(|| unsafe {
            let mut item = std::ptr::null_mut();
            SHParseDisplayName(windows::core::PCWSTR(wide.as_ptr()), None, &mut item, 0, None)?;
            let result = action(item);
            CoTaskMemFree(Some(item.cast()));
            result
        })
    }

    use windows::Win32::UI::Shell::{Common::ITEMIDLIST, ILFree};

    struct FolderId(*mut ITEMIDLIST);

    impl Drop for FolderId {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { ILFree(Some(self.0)) };
            }
        }
    }

    pub(super) fn select_when_ready(item: *const ITEMIDLIST) -> bool {
        use std::{thread, time::{Duration, Instant}};
        use windows::Win32::UI::Shell::{ILClone, ILFindLastID, ILRemoveLastID, IShellWindows, ShellWindows};
        unsafe {
            let folder = FolderId(ILClone(item));
            if folder.0.is_null() {
                return false;
            }
            if !ILRemoveLastID(Some(folder.0)).as_bool() {
                return true;
            }
            let child = ILFindLastID(item);
            let Ok(windows) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_LOCAL_SERVER) else {
                return false;
            };
            // A new Explorer view can clear a selection while loading its folder layout.
            // Check the selection across several updates before returning.
            let started = Instant::now();
            let mut selected_since = None;
            while started.elapsed() < Duration::from_millis(1500) {
                if select_in_folder(&windows, folder.0, child) {
                    if selected_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(240) {
                        return true;
                    }
                } else {
                    selected_since = None;
                }
                thread::sleep(Duration::from_millis(60));
            }
            false
        }
    }

    unsafe fn select_in_folder(
        windows: &windows::Win32::UI::Shell::IShellWindows,
        folder: *const ITEMIDLIST,
        child: *const ITEMIDLIST,
    ) -> bool {
        use windows::core::Interface;
        use windows::Win32::{
            System::{Com::IServiceProvider, Variant::VARIANT},
            UI::{
                Shell::{IFolderView, IFolderView2, ILIsEqual, IPersistFolder2, IShellBrowser, IShellView,
                    SID_STopLevelBrowser, SVSI_DESELECTOTHERS, SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT},
                WindowsAndMessaging::GetForegroundWindow,
            },
        };

        unsafe {
            let flags = (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0) as u32;
            let foreground = GetForegroundWindow();
            let select = |view: IShellView| {
                let selected = view.cast::<IFolderView2>().and_then(|view| view.GetSelectionState(child))
                    .is_ok_and(|state| state & SVSI_SELECT.0 as u32 != 0);
                if !selected {
                    let _ = view.SelectItem(child, flags);
                }
                selected
            };
            let mut matching_view = None;
            for index in (0..windows.Count().unwrap_or(0)).rev() {
                let found = (|| -> windows::core::Result<_> {
                    let service = windows.Item(&VARIANT::from(index))?.cast::<IServiceProvider>()?;
                    let browser: IShellBrowser = service.QueryService(&SID_STopLevelBrowser)?;
                    let view = browser.QueryActiveShellView()?;
                    let id = view.cast::<IFolderView>()?.GetFolder::<IPersistFolder2>()?.GetCurFolder()?;
                    let actual = FolderId(id);
                    let matches = !actual.0.is_null() && ILIsEqual(actual.0, folder).as_bool();
                    Ok((matches, browser.GetWindow()?, view))
                })();
                if let Ok((true, hwnd, view)) = found {
                    if hwnd == foreground {
                        return select(view);
                    }
                    matching_view.get_or_insert(view);
                }
            }
            matching_view.is_some_and(select)
        }
    }

    pub(super) fn apartment(f: impl FnOnce() -> windows::core::Result<()>) -> Result<(), String> {
        // Run the native popup on the window thread so shell messages can reach
        // its owner while TrackPopupMenu is pumping the modal message loop.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|e| e.to_string())?;
            let result = f();
            CoUninitialize();
            result.map_err(|e| e.to_string())
        }
    }
}

#[cfg(windows)]
pub(crate) fn reveal(path: &Path) -> Result<(), String> {
    use windows::Win32::UI::Shell::SHOpenFolderAndSelectItems;
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    std::fs::metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    win::with_item(&path, |item| {
        unsafe { SHOpenFolderAndSelectItems(item, None, 0) }?;
        if win::select_when_ready(item) { return Ok(()); }
        Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            "Explorer opened the folder, but the file selection could not be confirmed",
        ))
    })
}

#[cfg(all(test, windows))]
#[test]
fn explorer_reveal_resolves_the_full_sample_path() {
    use windows::Win32::UI::Shell::SHGetPathFromIDListW;
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Kick, bright \u{00e9}.wav");
    std::fs::write(&file, []).unwrap();
    win::with_item(&file, |item| {
        let mut path = [0; 260];
        assert!(unsafe { SHGetPathFromIDListW(item, &mut path) }.as_bool());
        let end = path.iter().position(|&ch| ch == 0).unwrap();
        let actual = std::path::PathBuf::from(String::from_utf16(&path[..end]).unwrap());
        assert_eq!(actual.canonicalize().unwrap(), file.canonicalize().unwrap());
        Ok(())
    }).unwrap();
}

#[cfg(all(test, windows))]
#[test]
fn explorer_reveal_rejects_a_missing_path_before_opening_a_window() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("Missing, sample.wav");
    assert!(reveal(&missing).unwrap_err().contains("Missing, sample.wav"));
}

#[cfg(windows)]
pub(crate) fn shell_menu(path: &Path) -> Result<(), String> {
    shell_action(path,false,None)
}

#[cfg(windows)]
pub(crate) fn shell_action(path: &Path, background:bool, verb:Option<&str>) -> Result<(), String> {
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::{
        Foundation::POINT,
        System::Com::CoTaskMemFree,
        UI::{Shell::*, WindowsAndMessaging::*},
    };
    if !path.is_absolute() || !path.exists() {
        return Err("Locate this item before opening its Explorer actions".into());
    }
    let verb=verb.map(std::ffi::CString::new).transpose().map_err(|e|e.to_string())?;
    let wide = win::wide(path);
    win::apartment(move || unsafe {
        let owner = GetForegroundWindow();
        let mut full = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut full, 0, None)?;
        let result = (|| {
            let context: IContextMenu = if background {
                let desktop=SHGetDesktopFolder()?;
                let folder:IShellFolder=desktop.BindToObject(full,None)?;
                folder.CreateViewObject(owner)?
            } else {
                let mut child = std::ptr::null_mut();
                let folder: IShellFolder = SHBindToParent(full, Some(&mut child))?;
                folder.GetUIObjectOf(owner, &[child as *const _], None)?
            };
            let menu = CreatePopupMenu()?;
            let result = (|| {
                context
                    .QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL)
                    .ok()?;
                if let Some(verb)=&verb {
                    return context.InvokeCommand(&CMINVOKECOMMANDINFO {
                        cbSize:std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                        hwnd:owner,lpVerb:PCSTR(verb.as_ptr().cast()),nShow:1,..Default::default()
                    });
                }
                let mut pos = POINT::default();
                GetCursorPos(&mut pos)?;
                let id = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    pos.x,
                    pos.y,
                    Some(0),
                    owner,
                    None,
                )
                .0;
                if id > 0 {
                    let info = CMINVOKECOMMANDINFO {
                        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                        hwnd: owner,
                        lpVerb: PCSTR((id - 1) as usize as *const u8),
                        nShow: 1,
                        ..Default::default()
                    };
                    context.InvokeCommand(&info)?;
                }
                Ok(())
            })();
            let _ = DestroyMenu(menu);
            result
        })();
        CoTaskMemFree(Some(full.cast()));
        result
    })
}
