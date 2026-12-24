use std::net::{TcpListener, UdpSocket};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutostartStatus {
    Disabled,
    EnabledMatching,
    EnabledDifferentPath(String),
}

pub fn get_lan_ips() -> Vec<String> {
    let mut ips = Vec::new();
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                let ip = addr.ip().to_string();
                if ip != "0.0.0.0" && !ips.contains(&ip) {
                    ips.push(ip);
                }
            }
        }
    }
    if ips.is_empty() {
        ips.push("127.0.0.1".to_string());
    }
    ips
}

pub fn is_port_available(port: u16) -> bool {
    TcpListener::bind(("0.0.0.0", port)).is_ok()
}

pub fn open_folder(path: &Path) {
    #[cfg(windows)]
    {
        let _ = Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let _ = Command::new("cmd")
            .args(["/c", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = url;
    }
}

#[cfg(windows)]
pub fn get_autostart_status(current_exe: &Path) -> AutostartStatus {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(run_key) = hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run") else {
        return AutostartStatus::Disabled;
    };
    let Ok(val) = run_key.get_value::<String, _>("ScanQR") else {
        return AutostartStatus::Disabled;
    };

    let expected = format!("\"{}\" --minimized", current_exe.display());
    if val.eq_ignore_ascii_case(&expected) {
        AutostartStatus::EnabledMatching
    } else {
        AutostartStatus::EnabledDifferentPath(val)
    }
}

#[cfg(not(windows))]
pub fn get_autostart_status(_current_exe: &Path) -> AutostartStatus {
    AutostartStatus::Disabled
}

#[cfg(windows)]
pub fn set_autostart(enabled: bool, current_exe: &Path) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let run_key = hkcu
        .open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", KEY_WRITE)
        .map_err(|e| format!("Không mở được Registry Run: {e}"))?;

    if enabled {
        let cmd = format!("\"{}\" --minimized", current_exe.display());
        run_key
            .set_value("ScanQR", &cmd)
            .map_err(|e| format!("Không ghi được Registry Autostart: {e}"))?;
    } else {
        match run_key.delete_value("ScanQR") {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Không xóa được Registry Autostart: {e}")),
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_autostart(_enabled: bool, _current_exe: &Path) -> Result<(), String> {
    Ok(())
}

pub fn firewall_rule_name(port: u16) -> String {
    format!("ScanQR-TCP-{port}")
}

#[cfg(windows)]
pub fn check_firewall_rule(port: u16) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let rule = firewall_rule_name(port);
    let out = Command::new("netsh")
        .args(["advfirewall", "firewall", "show", "rule"])
        .arg(format!("name={rule}"))
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    match out {
        Ok(o) => o.status.success(),
        Err(_) => false,
    }
}

#[cfg(not(windows))]
pub fn check_firewall_rule(_port: u16) -> bool {
    false
}

#[cfg(windows)]
pub fn set_firewall_rule(port: u16, enable: bool, old_port: Option<u16>) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    let mut cmds = Vec::new();
    if let Some(op) = old_port {
        if op != port {
            let old_rule = firewall_rule_name(op);
            cmds.push(format!(
                "netsh advfirewall firewall delete rule name=\"{old_rule}\" >nul 2>&1"
            ));
        }
    }

    let rule = firewall_rule_name(port);
    if enable {
        cmds.push(format!(
            "netsh advfirewall firewall delete rule name=\"{rule}\" >nul 2>&1"
        ));
        cmds.push(format!(
            "netsh advfirewall firewall add rule name=\"{rule}\" dir=in action=allow protocol=TCP localport={port}"
        ));
    } else {
        cmds.push(format!(
            "netsh advfirewall firewall delete rule name=\"{rule}\""
        ));
    }

    let full_cmd = format!("/c {}", cmds.join(" & "));
    let verb = to_wide("runas");
    let file = to_wide("cmd.exe");
    let params = to_wide(&full_cmd);

    let res = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            ptr::null(),
            SW_HIDE,
        )
    };
    if (res as usize) <= 32 {
        return Err("Người dùng đã hủy cấp quyền UAC hoặc không thể chạy netsh".to_string());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_firewall_rule(_port: u16, _enable: bool, _old_port: Option<u16>) -> Result<(), String> {
    Ok(())
}
