//! offhandy.exe lets Claude use websites and desktop apps in the background, while the user keeps the mouse, the keyboard and the front
//! window. One program has three roles: the client passes its steps to the engine and prints the answer, the engine does them and stays
//! in memory, and the view shows the user what happens. An MCP server is a client too. See docs/design.md.

mod client;
mod doctor;
mod engine;
mod hands;
mod mcp;
mod name;
mod refuse;
mod settings;
mod start;
mod view;

use windows_sys::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};

fn main() {
    // A DLL beside the program, for example in the folder for downloads, must not get into it.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    let args: Vec<_> = std::env::args_os().skip(1).map(|word| word.to_string_lossy().into_owned()).collect();
    match &args[..] {
        words if settings::words(words).is_some() => settings::main(),
        [role, ..] if role == "--engine" => engine::main(),
        [role, ..] if role == "--view" => view::main(),
        [role] if role == "mcp" => mcp::main(),
        [role] if role == "doctor" => doctor::main(),
        _ => client::main(),
    }
}
