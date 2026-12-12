#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod acrylic;
mod anim;
mod app;
mod config;
mod layout;
mod monitor;
mod renderer;
mod theme;
mod tray;
mod window_mgr;

use config::{config_file_path, load_or_create_config};
use monitor::{enable_per_monitor_dpi, enumerate_monitors};
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::Threading::CreateMutexW;

fn attach_parent_console_if_needed() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Registers WinControl to run at Windows startup via the HKCU Run registry key.
fn install_startup() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    let exe_path = std::env::current_exe()
        .expect("Cannot determine current executable path");
    let exe_str = exe_path.to_string_lossy().into_owned();

    // Build a wide (UTF-16) string for the registry value data
    let value_data: Vec<u16> = OsStr::new(&exe_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let key_path: Vec<u16> = OsStr::new("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = OsStr::new("WinControl")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        use windows::Win32::System::Registry::{
            RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ,
        };
        use windows::core::PCWSTR;

        let mut hkey = windows::Win32::System::Registry::HKEY::default();
        let res = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_path.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if res.is_ok() {
            let data_bytes = std::slice::from_raw_parts(
                value_data.as_ptr() as *const u8,
                (value_data.len() - 1) * 2, // exclude null terminator
            );
            let _ = RegSetValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                None,
                REG_SZ,
                Some(data_bytes),
            );
            let _ = windows::Win32::System::Registry::RegCloseKey(hkey);
            println!("✓ WinControl will now start automatically with Windows.");
            println!("  Registered: {exe_str}");
        } else {
            eprintln!("✗ Failed to open registry key for startup registration.");
            std::process::exit(1);
        }
    }
}

/// Removes WinControl from Windows startup and cleans up all app data.
fn uninstall() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    let key_path: Vec<u16> = OsStr::new("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = OsStr::new("WinControl")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        use windows::Win32::System::Registry::{
            RegDeleteValueW, RegOpenKeyExW, HKEY_CURRENT_USER, KEY_SET_VALUE,
        };
        use windows::core::PCWSTR;

        let mut hkey = windows::Win32::System::Registry::HKEY::default();
        let res = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_path.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if res.is_ok() {
            let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            let _ = windows::Win32::System::Registry::RegCloseKey(hkey);
            println!("✓ Removed WinControl from Windows startup.");
        } else {
            println!("  (Startup entry not found — skipping)");
        }
    }

    // Give Windows' own snap back if WinControl was the one that switched it off.
    if load_or_create_config(&config_file_path()).windows_snap_turned_off {
        window_mgr::set_system_snap(true);
        println!("✓ Turned Windows' built-in snap back on.");
    }

    // Remove config/data directory: %APPDATA%\WinControl
    if let Ok(appdata) = std::env::var("APPDATA") {
        let data_dir = std::path::PathBuf::from(appdata).join("WinControl");
        if data_dir.exists() {
            match std::fs::remove_dir_all(&data_dir) {
                Ok(_) => println!("✓ Removed app data: {}", data_dir.display()),
                Err(e) => eprintln!("✗ Could not remove {}: {e}", data_dir.display()),
            }
        } else {
            println!("  (No app data directory found — skipping)");
        }
    }

    println!("\nWinControl has been uninstalled.");
    println!("You may now delete the WinControl.exe file manually.");
}

/// Hourly: if GitHub's latest release tag differs from ours, re-run install.ps1, which
/// downloads it, stops this process and launches the new exe. Only CI builds carry a tag,
/// so local/dev builds never replace themselves.
fn spawn_auto_update() {
    let Some(tag) = option_env!("WINCONTROL_TAG") else { return };
    let script = format!(
        "$ProgressPreference='SilentlyContinue';\
         [Net.ServicePointManager]::SecurityProtocol=[Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12;\
         $t=(Invoke-RestMethod -UseBasicParsing https://api.github.com/repos/Sapfire151/WinControl10/releases/latest).tag_name;\
         if($t -and $t -ne '{tag}'){{irm https://raw.githubusercontent.com/Sapfire151/WinControl10/master/install.ps1 | iex}}"
    );
    std::thread::spawn(move || loop {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Failures (offline, rate limit) are ignored; the next hour retries.
        let _ = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        std::thread::sleep(std::time::Duration::from_secs(3600));
    });
}

fn main() {
    enable_per_monitor_dpi();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(arg) = args.first() {
        attach_parent_console_if_needed();
        match arg.as_str() {
            "--help" | "-h" => {
                println!("WinControl - Windows Snap Layouts & Drag-to-Zone Manager");
                println!();
                println!("Usage:");
                println!("  wincontrol                 Start background tray application");
                println!("  wincontrol --install       Register WinControl to run at startup");
                println!("  wincontrol --uninstall     Remove startup entry & app data, then exit");
                println!("  wincontrol --list-monitors Print detected monitors and DPI scales");
                println!("  wincontrol --list-layouts  Print configured snap layouts");
                println!("  wincontrol --help          Show this help");
                return;
            }
            "--install" => {
                install_startup();
                return;
            }
            "--uninstall" => {
                uninstall();
                return;
            }
            "--list-monitors" => {
                for m in enumerate_monitors() {
                    println!(
                        "{} (primary={}) scale={:.2}x bounds={}x{} work=({},{}..{},{})",
                        m.name,
                        m.is_primary,
                        m.dpi_scale,
                        m.bounds.width(),
                        m.bounds.height(),
                        m.work_area.left,
                        m.work_area.top,
                        m.work_area.right,
                        m.work_area.bottom,
                    );
                }
                return;
            }
            "--list-layouts" => {
                let cfg = load_or_create_config(&config_file_path());
                for (i, layout) in cfg.layouts.iter().enumerate() {
                    println!(
                        "{}. [{}] {} ({} zones) - {}",
                        i + 1,
                        layout.id,
                        layout.name,
                        layout.zones.len(),
                        layout.description
                    );
                }
                return;
            }
            other => {
                eprintln!("Unknown option: {other}. Run with --help for usage.");
                std::process::exit(2);
            }
        }
    }

    // Ensure single background instance
    unsafe {
        let _mutex = CreateMutexW(None, false, w!("Local\\WinControl_SingleInstance_Mutex"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }

    spawn_auto_update();

    if let Err(err) = app::run_application() {
        attach_parent_console_if_needed();
        eprintln!("WinControl error: {err}");
        std::process::exit(1);
    }
}
