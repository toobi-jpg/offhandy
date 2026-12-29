//! What File Explorer or the desktop opens with a double click, the Enter key or "Open" in a menu: never a program or a script.

use super::desk::{class, is_desktop, root};
use super::fail;
use super::scroll::around;
use super::start::{in_shell, taken};
use super::uia::Control;
use crate::engine::run::Stop;
use crate::engine::text::{norm, quote};
use crate::refuse;
use std::path::{Path, PathBuf};
use windows::core::Interface;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IDispatch, IServiceProvider, CLSCTX_LOCAL_SERVER};
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_LINK};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

/// The entries of the Control Panel, by category and all at once. They open a window of Windows.
const CONTROL_PANEL: [&str; 2] = ["::{26EE0668-A00A-44D7-9371-BEB064C98683}", "::{21EC2020-3AEA-1069-A2DD-08002B30309D}"];

pub fn is_explorer(window: isize) -> bool {
    class(window) == "CabinetWClass" || is_desktop(window)
}

unsafe fn runs(item: &IShellItem) -> windows::core::Result<bool> {
    let is = |what| item.GetAttributes(what).is_ok_and(|has| has.contains(what));
    if is(SFGAO_FOLDER) {
        return Ok(false);
    }
    let link = is(SFGAO_LINK);
    let target = if link { item.cast::<IShellItem2>()?.GetString(&PKEY_Link_TargetParsingPath).ok() } else { None };
    let file = taken(target.map_or_else(|| item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING), Ok)?);
    let path = Path::new(&file);
    if path.is_absolute() {
        return Ok(refuse::runs(path));
    }
    // an app of the Start menu and the address of a website are no files
    Ok(link || !CONTROL_PANEL.iter().any(|panel| file.starts_with(panel)))
}

/// What the windows of File Explorer and the desktop show. A window has one view for each of its tabs.
unsafe fn views() -> windows::core::Result<Vec<IShellView>> {
    let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let mut open: Vec<IDispatch> = (0..all.Count()?).filter_map(|i| all.Item(&VARIANT::from(i)).ok()).collect();
    open.extend(all.FindWindowSW(&VARIANT::from(0), &VARIANT::default(), SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH));
    let view = |window: IDispatch| -> windows::core::Result<IShellView> {
        window.cast::<IServiceProvider>()?.QueryService::<IShellBrowser>(&SID_STopLevelBrowser)?.QueryActiveShellView()
    };
    Ok(open.into_iter().filter_map(|window| view(window).ok()).collect())
}

/// The windows of File Explorer with the folder that each one shows now.
pub fn folders() -> Result<Vec<(isize, PathBuf)>, Stop> {
    in_shell(|| unsafe {
        let shown = |view: IShellView| -> windows::core::Result<(isize, PathBuf)> {
            let (at, mut path) = (view.GetWindow()?, [0u16; 260]);
            let folder = view.cast::<IFolderView>()?.GetFolder::<IPersistFolder2>()?.GetCurFolder()?;
            let told = IsWindowVisible(at).as_bool() && SHGetPathFromIDListW(folder, &mut path).as_bool();
            CoTaskMemFree(Some(folder.cast()));
            let path = String::from_utf16_lossy(&path[..path.iter().position(|unit| *unit == 0).unwrap_or(0)]);
            told.then(|| (root(at.0 as isize), path.into())).ok_or_else(windows::core::Error::empty)
        };
        Ok(views()?.into_iter().filter_map(|view| shown(view).ok()).collect())
    })
}

/// The files that these windows show: those with this name, and those that are chosen when that is asked, each with whether opening it runs it.
/// None when none of the windows shows files.
fn meant(windows: Vec<isize>, name: Option<String>, chosen: bool) -> Result<Option<Vec<(String, bool)>>, Stop> {
    in_shell(move || unsafe {
        let mut found = None;
        for view in views()? {
            let at = view.GetWindow()?;
            if !windows.contains(&root(at.0 as isize)) || !IsWindowVisible(at).as_bool() {
                continue;
            }
            let (view, files) = (view.cast::<IFolderView>()?, found.get_or_insert_with(Vec::new));
            for (which, wanted) in [(SVGIO_SELECTION, chosen), (SVGIO_ALLVIEW, name.is_some())] {
                if !wanted || view.ItemCount(which)? == 0 {
                    continue;
                }
                let items: IShellItemArray = view.Items(which)?;
                for i in 0..items.GetCount()? {
                    let item = items.GetItemAt(i)?;
                    let called = taken(item.GetDisplayName(SIGDN_NORMALDISPLAY)?);
                    if which == SVGIO_SELECTION || name.as_ref().is_some_and(|name| norm(name) == norm(&called)) {
                        files.push((called, runs(&item)?));
                    }
                }
            }
        }
        Ok(found)
    })
}

fn refused(files: &[(String, bool)]) -> Result<(), Stop> {
    match files.iter().find(|(_, runs)| *runs) {
        Some((file, _)) => fail(format!(
            "REFUSED: opening {} can run a program or a script, and only the user does that; --start opens an app of the Start menu",
            quote(file, 90)
        )),
        None => Ok(()),
    }
}

/// Fails when opening this row of File Explorer or the desktop runs something. `chosen`: the key opens all that is chosen there.
pub fn may_open(c: &Control, chosen: bool) -> Result<(), Stop> {
    // the address bar and the field for the search are in no row, but the cell with the name of a file is
    if !is_explorer(c.window) || c.can_type() && c.row().is_none() {
        return Ok(());
    }
    let mut row = Some(c.clone());
    while let Some(at) = row.as_ref().filter(|c| !c.is_row() && c.kind != "List") {
        row = around(at)?;
    }
    let Some(row) = row.filter(|row| row.kind != "TreeItem") else { return Ok(()) };
    let name = (row.kind != "List").then(|| row.name.clone());
    match meant(vec![c.window], name, chosen) {
        Ok(Some(files)) if row.kind == "List" || !files.is_empty() => refused(&files),
        _ => fail(format!("FAILED: Windows does not tell now what {} opens, so nothing was sent; try again", row.line(120))),
    }
}

/// The same for "Open" in a menu or in the ribbon of these windows, which takes what is chosen.
pub fn may_open_chosen(windows: Vec<isize>, path: &str) -> Result<(), Stop> {
    match meant(windows, None, true) {
        Ok(Some(files)) => refused(&files),
        Ok(None) => fail(format!(
            "REFUSED: {} can run a program here, and Windows does not tell which file is chosen; use the button of the dialog, or --key NAME enter for a folder",
            quote(path, 90)
        )),
        Err(_) => fail(format!("FAILED: Windows does not tell now what {} opens, so nothing was clicked; try again", quote(path, 90))),
    }
}
