#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    kbve_desktop_lib::devops::tmux::clear_launcher_env();
    kbve_desktop_lib::devops::forge::sign_in();
    if let Some(code) = kbve_desktop_lib::context_mcp::run_from_args() {
        std::process::exit(code);
    }
    if let Some(code) = kbve_desktop_lib::cli::run_from_args() {
        std::process::exit(code);
    }
    kbve_desktop_lib::run()
}
