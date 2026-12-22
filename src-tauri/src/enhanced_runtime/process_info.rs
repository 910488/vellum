//! Minimal process identity helpers.
//!
//! The bridge attestation has to prove which process adopted it, and the
//! qualification gates have to reject a stale attestation left behind by a
//! bridge that already exited. Both need process facts, not agent logic.

use std::path::PathBuf;

pub(crate) fn started_at(pid: u32) -> Option<std::time::SystemTime> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
        use windows_sys::Win32::System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut created: FILETIME = std::mem::zeroed();
            let mut exit: FILETIME = std::mem::zeroed();
            let mut kernel: FILETIME = std::mem::zeroed();
            let mut user: FILETIME = std::mem::zeroed();
            let ok = GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user);
            CloseHandle(handle);
            if ok == 0 {
                return None;
            }
            let ticks =
                (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
            let since_epoch = ticks.checked_sub(116_444_736_000_000_000)?;
            Some(
                std::time::UNIX_EPOCH
                    + std::time::Duration::from_nanos(since_epoch.checked_mul(100)?),
            )
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let output = std::process::Command::new("ps")
            .env("LC_ALL", "C")
            .args(["-p", &pid.to_string(), "-o", "lstart="])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let naive =
            chrono::NaiveDateTime::parse_from_str(text.trim(), "%a %b %e %H:%M:%S %Y").ok()?;
        use chrono::TimeZone;
        let date = chrono::Local.from_local_datetime(&naive).single()?;
        let seconds = u64::try_from(date.timestamp()).ok()?;
        Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
    }
}

/// True when a process with this id currently exists.
pub fn pid_is_alive(pid: u32) -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::pid_is_alive(pid)
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix::pid_is_alive(pid)
    }
}

/// This process's parent. A parent id is fixed when a process is created, and
/// each lookup walks a snapshot of every process (about 20 ms on a busy
/// desktop), so the bridge asks the system once instead of at every step of
/// its startup.
pub fn own_parent_pid() -> Option<u32> {
    static PARENT: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *PARENT.get_or_init(|| parent_pid(std::process::id()))
}

pub fn parent_pid(pid: u32) -> Option<u32> {
    #[cfg(target_os = "windows")]
    {
        windows::parent_pid(pid)
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix::parent_pid(pid)
    }
}

pub fn executable_of(pid: u32) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        windows::executable_of(pid)
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix::executable_of(pid)
    }
}

/// A live process image. Used to name leftover Vellum hosts that still own
/// the local Proxy port or Codex config lease after this process stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessImage {
    pub pid: u32,
    pub executable: PathBuf,
}

/// True when `path` is a Vellum Desktop / Proxy host, not a sidecar or Codex.
pub fn is_vellum_host_executable(path: &std::path::Path) -> bool {
    let name = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(name.as_str(), "vellum-proxy-desktop" | "vellum")
}

/// Other Vellum host processes still running for this user.
///
/// Closing this window is not enough if an installed `vellum-proxy-desktop`
/// started from Explorer still holds 15721 and the Codex config lease. That
/// leftover is the live account injector, so a switch in this process is not.
pub fn leftover_vellum_hosts() -> Vec<ProcessImage> {
    let self_pid = std::process::id();
    let self_exe = std::env::current_exe().ok();
    process_images()
        .into_iter()
        .filter(|image| {
            image.pid != self_pid
                && is_vellum_host_executable(&image.executable)
                && self_exe
                    .as_ref()
                    .is_none_or(|ours| canonical(&image.executable) != canonical(ours))
        })
        .collect()
}

pub fn format_process_images(images: &[ProcessImage]) -> String {
    images
        .iter()
        .map(|image| format!("pid {} ({})", image.pid, image.executable.display()))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Sidecars this install ships. Codex Desktop, not Vellum, is their parent:
/// it runs the bridge through `CODEX_CLI_PATH`, and the bridge starts the
/// relay. Nothing about Vellum exiting reaches them. Earlier versions also
/// shipped the Enhanced core, and one can still be running after an upgrade.
const BUNDLED_SIDECAR_STEMS: [&str; 3] = [
    super::desktop_manager::BRIDGE_EXECUTABLE_STEM,
    "vellum-enhanced-codex",
    "vellum-codex-relay",
];

pub fn is_bundled_sidecar_executable(path: &std::path::Path) -> bool {
    let name = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    BUNDLED_SIDECAR_STEMS.contains(&name.as_str())
}

/// Sidecar processes running from this install's own files. Another install
/// (a dev build, a second copy) keeps its own sidecars.
pub fn bundled_sidecars() -> Vec<ProcessImage> {
    let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    else {
        return Vec::new();
    };
    let roots = crate::install_paths::resource_roots_for(&exe_dir)
        .iter()
        .map(|root| canonical(root))
        .collect::<Vec<_>>();
    let self_pid = std::process::id();
    process_images_matching(is_bundled_sidecar_executable)
        .into_iter()
        .filter(|image| {
            image.pid != self_pid && {
                let executable = canonical(&image.executable);
                roots.iter().any(|root| executable.starts_with(root))
            }
        })
        .collect()
}

/// Stops every sidecar of this install, children included, so an exited
/// Vellum leaves none holding its files open (the installer cannot overwrite
/// a running executable). Returns what it stopped.
pub fn terminate_bundled_sidecars() -> Vec<ProcessImage> {
    let sidecars = bundled_sidecars();
    for image in &sidecars {
        if let Err(error) = terminate_tree(image.pid) {
            log::warn!(
                "[Bridge] cannot stop sidecar pid {} ({}): {error}",
                image.pid,
                image.executable.display()
            );
        }
    }
    sidecars
}

/// Stops one process and, on Windows, everything it started.
pub fn terminate_tree(pid: u32) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let result = crate::process::background_command("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .output();
    #[cfg(not(target_os = "windows"))]
    let result = crate::process::background_command("kill")
        .args(["-TERM", &pid.to_string()])
        .output();
    let output = result?;
    if output.status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("process termination failed: {}", output.status)))
    }
}

fn process_images() -> Vec<ProcessImage> {
    process_images_matching(is_vellum_host_executable)
}

pub(crate) fn process_images_matching(matches: fn(&std::path::Path) -> bool) -> Vec<ProcessImage> {
    #[cfg(target_os = "windows")]
    {
        windows::process_images(matches)
    }
    #[cfg(not(target_os = "windows"))]
    {
        unix::process_images(matches)
    }
}

fn canonical(path: &std::path::Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(target_os = "windows")]
mod windows {
    use std::mem::size_of;
    use std::path::PathBuf;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    pub fn pid_is_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return false;
            }
            CloseHandle(handle);
        }
        true
    }

    pub fn parent_pid(pid: u32) -> Option<u32> {
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut parent = None;
            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    if entry.th32ProcessID == pid {
                        parent = Some(entry.th32ParentProcessID);
                        break;
                    }
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snapshot);
            parent
        }
    }

    pub fn executable_of(pid: u32) -> Option<PathBuf> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buffer = vec![0_u16; 32_768];
            let mut length = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length) != 0;
            CloseHandle(handle);
            ok.then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
        }
    }

    pub fn process_images(
        matches: fn(&std::path::Path) -> bool,
    ) -> Vec<super::ProcessImage> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut images = Vec::new();
        unsafe {
            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    let name_len = entry
                        .szExeFile
                        .iter()
                        .position(|&unit| unit == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..name_len]);
                    if matches(std::path::Path::new(&name)) {
                        if let Some(executable) = executable_of(entry.th32ProcessID) {
                            images.push(super::ProcessImage {
                                pid: entry.th32ProcessID,
                                executable,
                            });
                        }
                    }
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snapshot);
        }
        images
    }
}

#[cfg(not(target_os = "windows"))]
mod unix {
    use std::path::PathBuf;

    pub fn pid_is_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    pub fn parent_pid(pid: u32) -> Option<u32> {
        ps_field(pid, "ppid=").and_then(|value| value.parse().ok())
    }

    pub fn executable_of(pid: u32) -> Option<PathBuf> {
        ps_field(pid, "comm=")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }

    fn ps_field(pid: u32, format: &str) -> Option<String> {
        let output = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", format])
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|value| !value.is_empty())
    }

    pub fn process_images(
        matches: fn(&std::path::Path) -> bool,
    ) -> Vec<super::ProcessImage> {
        let output = std::process::Command::new("ps")
            .args(["-axo", "pid=,comm="])
            .output()
            .ok();
        let Some(output) = output.filter(|output| output.status.success()) else {
            return Vec::new();
        };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                let (pid, rest) = line.split_once(char::is_whitespace)?;
                let pid = pid.parse::<u32>().ok()?;
                let comm = rest.trim();
                let named = std::path::PathBuf::from(comm);
                if !matches(&named) {
                    return None;
                }
                Some(super::ProcessImage {
                    pid,
                    executable: executable_of(pid).unwrap_or(named),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_is_alive_and_pid_zero_is_not() {
        assert!(pid_is_alive(std::process::id()));
        assert!(!pid_is_alive(0));
    }

    #[test]
    fn bundled_sidecar_names_cover_the_bridge_core_and_relay_only() {
        for name in [
            "vellum-codex-app-server.exe",
            "vellum-enhanced-codex.exe",
            "vellum-codex-relay",
        ] {
            assert!(is_bundled_sidecar_executable(std::path::Path::new(name)), "{name}");
        }
        for name in ["vellum-proxy-desktop.exe", "vellum.exe", "codex.exe", "ChatGPT.exe"] {
            assert!(!is_bundled_sidecar_executable(std::path::Path::new(name)), "{name}");
        }
    }

    #[test]
    fn vellum_host_names_do_not_include_the_bridge_sidecar() {
        assert!(is_vellum_host_executable(std::path::Path::new(
            "vellum-proxy-desktop.exe"
        )));
        assert!(is_vellum_host_executable(std::path::Path::new(
            "/Applications/Vellum.app/Contents/MacOS/vellum"
        )));
        assert!(!is_vellum_host_executable(std::path::Path::new(
            "vellum-codex-app-server.exe"
        )));
        assert!(!is_vellum_host_executable(std::path::Path::new(
            "codex.exe"
        )));
    }
}
