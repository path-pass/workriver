// No console window on a release build of other systems; macOS has none either way.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    workriver_desktop::run();
}
