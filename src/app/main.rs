//! Kanali: ứng dụng chính (khay hệ thống + giao diện), không hiện cửa sổ console.
//!
//!   kanali.exe                chạy nền (nếu chưa chạy) và mở giao diện
//!   kanali.exe --background   chỉ chạy nền (dùng khi tự khởi động cùng Windows)
//!   kanali.exe --ui           chỉ mở giao diện
#![windows_subsystem = "windows"]

mod daemon;
mod giphy;
mod lian_direct;
mod lian_lcd;
mod library;
mod media;
mod mediax;
mod presets;
mod system;
mod tinyuz;
mod ui;
mod zotac_direct;

use std::{env, process::Command, time::Duration};

use kanali_rs::config;

pub(crate) fn spawn_self(arg: &str) {
    if let Ok(exe) = env::current_exe() {
        let _ = Command::new(exe).arg(arg).spawn();
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write(config::data_dir().join("crash.log"), format!("{info}"));
    }));

    let args: Vec<String> = env::args().skip(1).collect();
    if let [action, input, output] = &args[..] {
        if action == "--encode-mediax" {
            std::process::exit(mediax::worker(input, output).err().unwrap_or(0));
        }
    }
    let has = |f: &str| args.iter().any(|a| a == f);

    // Dọn file chương trình cũ còn sót sau lần cập nhật trước.
    if let Ok(exe) = env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
    kanali_rs::autostart::cleanup_legacy();
    if config::load_opt::<config::Config>(&config::config_path()).is_some_and(|c| c.autostart)
        && !kanali_rs::autostart::is_enabled()
    {
        let _ = kanali_rs::autostart::set(true);
    }

    if has("--library") {
        library::run();
        return;
    }
    if has("--giphy") {
        if let Err(error) = giphy::browse() {
            rfd::MessageDialog::new()
                .set_title("GIPHY")
                .set_description(error)
                .show();
        }
        return;
    }

    if has("--ui") {
        ui::run();
        return;
    }

    let quiet = has("--background");
    // Sau khi cập nhật, tiến trình cũ cần vài giây để nhả khóa.
    let wait = if quiet || has("--after-update") {
        Duration::from_secs(8)
    } else {
        Duration::from_millis(300)
    };

    match config::acquire_lock("daemon.lock", wait) {
        Some(lock) => {
            if !quiet {
                spawn_self("--ui");
            }
            daemon::run(lock);
        }
        None => {
            if !quiet
                && config::load_opt::<config::State>(&config::state_path()).is_some_and(|s| {
                    !s.version.is_empty() && s.version != env!("CARGO_PKG_VERSION")
                })
            {
                rfd::MessageDialog::new().set_title("Đang chạy Kanali Lite phiên bản cũ")
                    .set_description("Chọn Thoát trên biểu tượng Kanali Lite ở khay hệ thống, rồi mở lại bản mới để sử dụng các sửa lỗi USB.")
                    .show();
                return;
            }
            if !quiet {
                spawn_self("--ui");
            }
        }
    }
}
