//! Embedded Windows `VirtMonIddCx` driver extractor and automatic UAC installer.
//!
//! When `dist/windows-driver/<arch>/{VirtMonIddCx.dll, VirtMonIddCx.inf, virtmoniddcx.cat}`
//! exists at compile time, `build.rs` embeds those ~62 KB files directly into the binary
//! so end users get a true single-executable experience on Windows.

use std::path::{Path, PathBuf};
use virtmon_core::{Result, VirtMonError};

pub const DRIVER_HARDWARE_ID: &str = "Root\\VirtMonIddCx";
pub const DEFAULT_DRIVER_EXTRACT_DIR: &str = r"C:\ProgramData\VirtMon\driver";
pub const DEFAULT_IDDCX_CONFIG_PATH: &str = r"C:\ProgramData\VirtMon\iddcx_config.json";
pub const INSTALL_LOG_PATH: &str = r"C:\ProgramData\VirtMon\install.log";

#[cfg(has_embedded_virtmon_driver)]
const EMBEDDED_DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/VirtMonIddCx.dll"));
#[cfg(has_embedded_virtmon_driver)]
const EMBEDDED_INF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/VirtMonIddCx.inf"));
#[cfg(has_embedded_virtmon_driver)]
const EMBEDDED_CAT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/virtmoniddcx.cat"));

/// Returns `true` if `VirtMonIddCx` was embedded into this executable at build time.
pub fn has_embedded_driver() -> bool {
    cfg!(has_embedded_virtmon_driver)
}

/// Returns total embedded driver package size in bytes (0 if not embedded).
pub fn embedded_driver_size_bytes() -> usize {
    #[cfg(has_embedded_virtmon_driver)]
    {
        EMBEDDED_DLL.len() + EMBEDDED_INF.len() + EMBEDDED_CAT.len()
    }
    #[cfg(not(has_embedded_virtmon_driver))]
    {
        0
    }
}

/// Extracts the embedded `VirtMonIddCx` package into `dest_dir` and returns the INF path.
pub fn extract_embedded_driver(dest_dir: &Path) -> Result<PathBuf> {
    #[cfg(has_embedded_virtmon_driver)]
    {
        use std::fs;
        fs::create_dir_all(dest_dir)?;
        fs::write(dest_dir.join("VirtMonIddCx.dll"), EMBEDDED_DLL)?;
        fs::write(dest_dir.join("VirtMonIddCx.inf"), EMBEDDED_INF)?;
        fs::write(dest_dir.join("virtmoniddcx.cat"), EMBEDDED_CAT)?;
        Ok(dest_dir.join("VirtMonIddCx.inf"))
    }
    #[cfg(not(has_embedded_virtmon_driver))]
    {
        let _ = dest_dir;
        Err(VirtMonError::MissingRequirement(
            "VirtMonIddCx driver is not embedded in this build. Run .\\drivers\\windows\\build.ps1 first.".to_string(),
        ))
    }
}

/// Ensures `C:\ProgramData\VirtMon\iddcx_config.json` exists with safe defaults.
pub fn ensure_default_iddcx_config() -> Result<()> {
    let path = Path::new(DEFAULT_IDDCX_CONFIG_PATH);
    if path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let default_json = r#"{
  "monitor_count": 1,
  "modes": [
    { "width": 2560, "height": 1440, "refresh_hz": 60 },
    { "width": 1920, "height": 1080, "refresh_hz": 60 }
  ]
}
"#;
    std::fs::write(path, default_json)?;
    Ok(())
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::process::Command;
    use std::ptr;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct SpDevInfoData {
        cb_size: u32,
        class_guid: Guid,
        dev_inst: u32,
        reserved: usize,
    }

    const GUID_DEVCLASS_DISPLAY: Guid = Guid {
        data1: 0x4d36e968,
        data2: 0xe325,
        data3: 0x11ce,
        data4: [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18],
    };

    const DICD_GENERATE_ID: u32 = 0x00000001;
    const SPDRP_HARDWAREID: u32 = 0x00000001;
    const DIF_REGISTERDEVICE: u32 = 0x00000019;
    const INSTALLFLAG_FORCE: u32 = 0x00000001;
    const INVALID_HANDLE_VALUE: isize = -1;

    #[link(name = "setupapi")]
    extern "system" {
        fn SetupDiCreateDeviceInfoList(class_guid: *const Guid, hwnd_parent: *mut core::ffi::c_void) -> isize;
        fn SetupDiCreateDeviceInfoW(
            device_info_set: isize,
            device_name: *const u16,
            class_guid: *const Guid,
            device_description: *const u16,
            hwnd_parent: *mut core::ffi::c_void,
            creation_flags: u32,
            device_info_data: *mut SpDevInfoData,
        ) -> i32;
        fn SetupDiSetDeviceRegistryPropertyW(
            device_info_set: isize,
            device_info_data: *mut SpDevInfoData,
            property: u32,
            property_buffer: *const u8,
            property_buffer_size: u32,
        ) -> i32;
        fn SetupDiCallClassInstaller(
            install_function: u32,
            device_info_set: isize,
            device_info_data: *mut SpDevInfoData,
        ) -> i32;
        fn SetupDiDestroyDeviceInfoList(device_info_set: isize) -> i32;
    }

    #[link(name = "newdev")]
    extern "system" {
        fn UpdateDriverForPlugAndPlayDevicesW(
            hwnd_parent: *mut core::ffi::c_void,
            hardware_id: *const u16,
            full_inf_path: *const u16,
            install_flags: u32,
            reboot_required: *mut i32,
        ) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn to_wide_multi_sz(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain([0, 0]).collect()
    }

    fn log_line(msg: &str) {
        let path = Path::new(INSTALL_LOG_PATH);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{msg}");
        }
    }

    /// Returns `true` if any `Root\VirtMonIddCx` device node exists in Windows PnP.
    ///
    /// Note: `pnputil /enum-devices /deviceid Root\VirtMonIddCx` prints matching
    /// `Instance ID:` lines (it does NOT echo the hardware ID string itself).
    pub fn is_virtmon_adapter_present() -> bool {
        Command::new("pnputil")
            .args(["/enum-devices", "/deviceid", DRIVER_HARDWARE_ID])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .any(|l| l.trim().starts_with("Instance ID:"))
            })
            .unwrap_or(false)
    }

    /// Returns `true` if the `VirtMonIddCx` driver package is installed in the Driver Store.
    pub fn is_driver_in_store() -> bool {
        Command::new("pnputil")
            .arg("/enum-drivers")
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .to_ascii_lowercase()
                    .contains("virtmoniddcx")
            })
            .unwrap_or(false)
    }

    /// Attempts to restart any active `Root\VirtMonIddCx` device so it re-reads `iddcx_config.json`.
    pub fn restart_virtmon_adapter() -> Option<String> {
        let out = Command::new("pnputil")
            .args(["/enum-devices", "/deviceid", DRIVER_HARDWARE_ID])
            .output()
            .ok()?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut restarted = 0usize;
        for line in stdout.lines() {
            let trimmed = line.trim();
            if let Some(instance_id) = trimmed.strip_prefix("Instance ID:") {
                let id = instance_id.trim();
                if !id.is_empty() {
                    let ok = Command::new("pnputil")
                        .args(["/restart-device", id])
                        .output()
                        .map(|o| o.status.success())
                        .unwrap_or(false);
                    if ok {
                        restarted += 1;
                    }
                }
            }
        }
        if restarted > 0 {
            Some(format!("Restarted {restarted} VirtMon Virtual Display Adapter(s)."))
        } else {
            None
        }
    }

    /// Launches the current executable elevated via Windows UAC with `arg` (e.g. `--install-driver-elevated`).
    pub fn launch_elevated_install(arg: &str) -> Result<String> {
        let exe = std::env::current_exe()?;
        let verb = to_wide_null("runas");
        let file = to_wide_null(&exe.to_string_lossy());
        let params = to_wide_null(arg);

        let result = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                ptr::null(),
                0, // SW_HIDE
            )
        };
        if result <= 32 {
            return Err(VirtMonError::Platform(format!(
                "UAC elevation declined or failed (ShellExecuteW code {result})."
            )));
        }
        Ok(format!(
            "Requested Administrator elevation to install VirtMonIddCx. Check {} for details.",
            INSTALL_LOG_PATH
        ))
    }

    /// Performs the actual driver extraction + Driver Store install + root device registration.
    /// Must be called from an elevated (Administrator) process.
    pub fn perform_elevated_install() -> Result<String> {
        log_line("=== VirtMonIddCx auto-install started ===");
        let dest = Path::new(DEFAULT_DRIVER_EXTRACT_DIR);
        let inf_path = extract_embedded_driver(dest)?;
        log_line(&format!("Extracted driver package to {}", dest.display()));

        ensure_default_iddcx_config()?;
        log_line("Ensured default C:\\ProgramData\\VirtMon\\iddcx_config.json");

        // 1. Add driver package to Windows Driver Store.
        let pnp_out = Command::new("pnputil")
            .args(["/add-driver", &inf_path.to_string_lossy(), "/install"])
            .output()?;
        let pnp_stdout = String::from_utf8_lossy(&pnp_out.stdout);
        log_line(&format!("pnputil exit={:?}: {}", pnp_out.status.code(), pnp_stdout.trim()));

        // Exit code 0 = installed; 259 (ERROR_NO_MORE_ITEMS) = already exists and is up-to-date.
        let pnp_code = pnp_out.status.code();
        if !pnp_out.status.success() && pnp_code != Some(259) {
            let lower = pnp_stdout.to_ascii_lowercase();
            let reason = if pnp_code == Some(-2146762487)
                || lower.contains("not trusted")
            {
                "Driver certificate is not trusted yet (0x800B0109). For local self-signed builds: \
                 import the test cert into LocalMachine\\Root and LocalMachine\\TrustedPublisher, \
                 enable Test Signing Mode (bcdedit /set testsigning on, Secure Boot off), and reboot."
            } else {
                "pnputil /add-driver failed. See C:\\ProgramData\\VirtMon\\install.log for details."
            };
            log_line(reason);
            // Stop before creating an orphan ROOT\DISPLAY\000x node when the driver isn't trusted.
            return Err(VirtMonError::Platform(reason.to_string()));
        }

        // 2. Register Root\VirtMonIddCx software device node if missing.
        if !is_virtmon_adapter_present() {
            unsafe {
                let dev_set = SetupDiCreateDeviceInfoList(&GUID_DEVCLASS_DISPLAY, ptr::null_mut());
                if dev_set == INVALID_HANDLE_VALUE {
                    let err = GetLastError();
                    let msg = format!("SetupDiCreateDeviceInfoList failed (Win32 error {err})");
                    log_line(&msg);
                    return Err(VirtMonError::Platform(msg));
                }

                let mut dev_info = SpDevInfoData {
                    cb_size: std::mem::size_of::<SpDevInfoData>() as u32,
                    class_guid: GUID_DEVCLASS_DISPLAY,
                    dev_inst: 0,
                    reserved: 0,
                };

                let dev_name = to_wide_null("DISPLAY");
                let dev_desc = to_wide_null("VirtMon Virtual Display Adapter");
                let created = SetupDiCreateDeviceInfoW(
                    dev_set,
                    dev_name.as_ptr(),
                    &GUID_DEVCLASS_DISPLAY,
                    dev_desc.as_ptr(),
                    ptr::null_mut(),
                    DICD_GENERATE_ID,
                    &mut dev_info,
                );
                if created == 0 {
                    let err = GetLastError();
                    SetupDiDestroyDeviceInfoList(dev_set);
                    let msg = format!("SetupDiCreateDeviceInfoW failed (Win32 error {err})");
                    log_line(&msg);
                    return Err(VirtMonError::Platform(msg));
                }

                let hw_id = to_wide_multi_sz(DRIVER_HARDWARE_ID);
                let byte_len = (hw_id.len() * std::mem::size_of::<u16>()) as u32;
                let prop_ok = SetupDiSetDeviceRegistryPropertyW(
                    dev_set,
                    &mut dev_info,
                    SPDRP_HARDWAREID,
                    hw_id.as_ptr() as *const u8,
                    byte_len,
                );
                if prop_ok == 0 {
                    let err = GetLastError();
                    SetupDiDestroyDeviceInfoList(dev_set);
                    let msg = format!("SetupDiSetDeviceRegistryPropertyW failed (Win32 error {err})");
                    log_line(&msg);
                    return Err(VirtMonError::Platform(msg));
                }

                let reg_ok = SetupDiCallClassInstaller(DIF_REGISTERDEVICE, dev_set, &mut dev_info);
                SetupDiDestroyDeviceInfoList(dev_set);
                if reg_ok == 0 {
                    let err = GetLastError();
                    let msg = format!("SetupDiCallClassInstaller failed (Win32 error {err})");
                    log_line(&msg);
                    return Err(VirtMonError::Platform(msg));
                }
                log_line("Registered Root\\VirtMonIddCx device node.");
            }
        }

        // 3. Bind driver INF to Root\VirtMonIddCx.
        let mut reboot_required: i32 = 0;
        let hw_wide = to_wide_null(DRIVER_HARDWARE_ID);
        let inf_wide = to_wide_null(&inf_path.to_string_lossy());
        let updated = unsafe {
            UpdateDriverForPlugAndPlayDevicesW(
                ptr::null_mut(),
                hw_wide.as_ptr(),
                inf_wide.as_ptr(),
                INSTALLFLAG_FORCE,
                &mut reboot_required,
            )
        };

        if updated == 0 {
            let err = unsafe { GetLastError() };
            let msg = format!(
                "UpdateDriverForPlugAndPlayDevicesW failed (Win32 error {err}). \
                 If using a self-signed local test build, trust the test cert and enable Test Signing Mode (bcdedit /set testsigning on)."
            );
            log_line(&msg);
            return Err(VirtMonError::Platform(msg));
        }

        let summary = if reboot_required != 0 {
            "VirtMonIddCx installed (reboot recommended to finish activation)."
        } else {
            "VirtMonIddCx installed and active."
        };
        log_line(summary);
        Ok(summary.to_string())
    }
}

#[cfg(target_os = "windows")]
pub use imp::{
    is_driver_in_store, is_virtmon_adapter_present, launch_elevated_install,
    perform_elevated_install, restart_virtmon_adapter,
};

#[cfg(not(target_os = "windows"))]
pub fn is_driver_in_store() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn is_virtmon_adapter_present() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn restart_virtmon_adapter() -> Option<String> {
    None
}

#[cfg(not(target_os = "windows"))]
pub fn launch_elevated_install(_arg: &str) -> Result<String> {
    Err(VirtMonError::UnsupportedOperation {
        backend: "windows-iddcx".to_string(),
        operation: "driver installation is only supported on Windows".to_string(),
    })
}

#[cfg(not(target_os = "windows"))]
pub fn perform_elevated_install() -> Result<String> {
    Err(VirtMonError::UnsupportedOperation {
        backend: "windows-iddcx".to_string(),
        operation: "driver installation is only supported on Windows".to_string(),
    })
}
