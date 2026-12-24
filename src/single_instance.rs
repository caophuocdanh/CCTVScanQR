use crate::paths::AppPaths;
use sha2::{Digest, Sha256};
use std::sync::mpsc::Sender;

#[derive(Debug, Clone)]
pub struct WakeupEvent {
    pub caller_exe: String,
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::ffi::OsStr;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use tokio::io::AsyncReadExt;
    use tokio::net::windows::named_pipe::ServerOptions;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn pipe_name_for(paths: &AppPaths) -> String {
        if paths.is_portable {
            let mut hasher = Sha256::new();
            hasher.update(paths.data_dir.to_string_lossy().as_bytes());
            let hash = hex::encode(hasher.finalize());
            format!(r"\\.\pipe\scanqr-control-{}", &hash[..12])
        } else {
            r"\\.\pipe\scanqr-control".to_string()
        }
    }

    fn mutex_name_for(paths: &AppPaths) -> String {
        if paths.is_portable {
            let mut hasher = Sha256::new();
            hasher.update(paths.data_dir.to_string_lossy().as_bytes());
            let hash = hex::encode(hasher.finalize());
            format!("Local\\ScanQR-{}", &hash[..12])
        } else {
            "Local\\ScanQR-SingleInstance".to_string()
        }
    }

    pub struct SingleInstanceGuard {
        mutex_handle: HANDLE,
    }

    unsafe impl Send for SingleInstanceGuard {}
    unsafe impl Sync for SingleInstanceGuard {}

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            unsafe {
                if !self.mutex_handle.is_null() {
                    CloseHandle(self.mutex_handle);
                }
            }
        }
    }

    pub enum AcquireResult {
        Primary(SingleInstanceGuard),
        AlreadyRunning { notified: bool },
    }

    pub fn acquire_or_notify(paths: &AppPaths, wakeup_tx: Sender<WakeupEvent>) -> AcquireResult {
        let mutex_name = to_wide(&mutex_name_for(paths));
        let handle = unsafe { CreateMutexW(ptr::null(), 1, mutex_name.as_ptr()) };
        if handle.is_null() {
            return AcquireResult::AlreadyRunning { notified: false };
        }

        let err = unsafe { GetLastError() };
        if err == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            let notified = notify_existing(paths);
            return AcquireResult::AlreadyRunning { notified };
        }

        let pipe_name = pipe_name_for(paths);
        std::thread::spawn(move || {
            listen_pipe(&pipe_name, wakeup_tx);
        });

        AcquireResult::Primary(SingleInstanceGuard {
            mutex_handle: handle,
        })
    }

    fn notify_existing(paths: &AppPaths) -> bool {
        let pipe_name = pipe_name_for(paths);
        let payload = format!("SHOW_WINDOW|{}", paths.exe_path.display());

        for _ in 0..4 {
            if let Ok(mut file) = OpenOptions::new().write(true).open(&pipe_name) {
                if file.write_all(payload.as_bytes()).is_ok() {
                    let _ = file.flush();
                    return true;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        false
    }

    fn listen_pipe(pipe_name: &str, wakeup_tx: Sender<WakeupEvent>) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };

        rt.block_on(async move {
            let mut first = true;
            loop {
                let mut builder = ServerOptions::new();
                if first {
                    builder.first_pipe_instance(true);
                    first = false;
                }
                let Ok(mut server) = builder.create(pipe_name) else {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    continue;
                };

                if server.connect().await.is_err() {
                    continue;
                }

                let tx = wakeup_tx.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    if let Ok(n) = server.read(&mut buf).await {
                        if n > 0 {
                            let msg = String::from_utf8_lossy(&buf[..n]).to_string();
                            if let Some(caller_exe) = msg.strip_prefix("SHOW_WINDOW|") {
                                let _ = tx.send(WakeupEvent {
                                    caller_exe: caller_exe.trim().to_string(),
                                });
                            }
                        }
                    }
                });
            }
        });
    }

    pub fn show_alert_already_running() {
        let title = to_wide("ScanQR đang chạy");
        let text = to_wide("Ứng dụng ScanQR đã được mở trước đó nhưng không phản hồi qua Pipe. Vui lòng kiểm tra khay hệ thống (System Tray) hoặc Task Manager.");
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                    | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION,
            );
        }
    }
}

#[cfg(not(windows))]
mod win_impl {
    use super::*;
    pub struct SingleInstanceGuard;
    pub enum AcquireResult {
        Primary(SingleInstanceGuard),
        AlreadyRunning { notified: bool },
    }
    pub fn acquire_or_notify(_paths: &AppPaths, _wakeup_tx: Sender<WakeupEvent>) -> AcquireResult {
        AcquireResult::Primary(SingleInstanceGuard)
    }
    pub fn show_alert_already_running() {}
}

pub use win_impl::{acquire_or_notify, show_alert_already_running, AcquireResult};
