#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win32;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    win32::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("该版本使用 Win32，请在 Windows 上编译运行。");
    std::process::exit(1);
}
