use serde::Serialize;
use std::{
    collections::HashSet,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use sysinfo::{Pid, ProcessesToUpdate, System};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PortEntry {
    protocol: String,
    local_address: String,
    local_port: u16,
    remote_address: Option<String>,
    remote_port: Option<u16>,
    state: Option<String>,
    pid: u32,
    process_name: Option<String>,
    process_path: Option<String>,
    user: Option<String>,
    command_line: Option<String>,
    parent_pid: Option<u32>,
    parent_name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessEntry {
    pid: u32,
    parent_pid: Option<u32>,
    name: String,
    path: Option<String>,
    user: Option<String>,
    command_line: Option<String>,
    rss_bytes: u64,
    private_bytes: u64,
    virtual_bytes: u64,
    cpu_percent: f32,
    uptime_seconds: i64,
    thread_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessListResult {
    entries: Vec<ProcessEntry>,
    captured_at: u64,
    backend: String,
    warning: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct KillResult {
    pid: u32,
    success: bool,
    message: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemMemoryInfo {
    total_bytes: u64,
    used_bytes: u64,
    free_bytes: u64,
    available_bytes: u64,
    cached_bytes: u64,
    compressed_bytes: u64,
    swap_total_bytes: u64,
    swap_used_bytes: u64,
    captured_at: u64,
    backend: String,
    warning: Option<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn output(command: &str, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(command);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let result = command.output().map_err(|error| error.to_string())?;
    if result.status.success() {
        Ok(String::from_utf8_lossy(&result.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&result.stderr).trim().to_owned())
    }
}

fn split_endpoint(value: &str) -> (String, u16) {
    let value = value.trim();
    if value.starts_with('[') {
        if let Some(end) = value.rfind("]:") {
            return (
                value[1..end].to_owned(),
                value[end + 2..].parse().unwrap_or_default(),
            );
        }
    }
    if let Some(index) = value.rfind(':') {
        return (
            value[..index].trim_matches(['[', ']']).to_owned(),
            value[index + 1..].parse().unwrap_or_default(),
        );
    }
    (value.trim_matches(['[', ']']).to_owned(), 0)
}

fn list_ports_blocking() -> Vec<PortEntry> {
    let mut system = System::new_all();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let raw = if cfg!(windows) {
        output("netstat", &["-ano"]).unwrap_or_default()
    } else {
        output(
            "sh",
            &["-c", "ss -H -tulnp 2>/dev/null || netstat -anv 2>/dev/null"],
        )
        .unwrap_or_default()
    };
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for line in raw.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.len() < 4 {
            continue;
        }
        let protocol = fields[0].to_uppercase();
        if !protocol.starts_with("TCP") && !protocol.starts_with("UDP") {
            continue;
        }
        let (local_address, local_port) = split_endpoint(fields[1]);
        if local_port == 0 {
            continue;
        }
        let tcp = protocol.starts_with("TCP");
        let (remote, state, pid) = if tcp && fields.len() >= 5 {
            (
                Some(fields[2]),
                Some(fields[3].to_owned()),
                fields[4].parse().unwrap_or(0),
            )
        } else {
            (
                fields.get(2).copied(),
                None,
                fields.last().and_then(|v| v.parse().ok()).unwrap_or(0),
            )
        };
        if !seen.insert((protocol.clone(), local_address.clone(), local_port, pid)) {
            continue;
        }
        let process = system.process(Pid::from_u32(pid));
        let parent_pid = process
            .and_then(|process| process.parent())
            .map(|pid| pid.as_u32());
        let (remote_address, remote_port) = remote
            .map(split_endpoint)
            .map(|(address, port)| (Some(address), Some(port)))
            .unwrap_or_default();
        entries.push(PortEntry {
            protocol: if local_address.contains(':') {
                format!("{}6", &protocol[..3])
            } else {
                protocol
            },
            local_address,
            local_port,
            remote_address,
            remote_port,
            state,
            pid,
            process_name: process.map(|process| process.name().to_string_lossy().into_owned()),
            process_path: process
                .and_then(|process| process.exe())
                .map(|path| path.to_string_lossy().into_owned()),
            user: None,
            command_line: process.map(|process| {
                process
                    .cmd()
                    .iter()
                    .map(|value| value.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ")
            }),
            parent_pid,
            parent_name: parent_pid
                .and_then(|pid| system.process(Pid::from_u32(pid)))
                .map(|process| process.name().to_string_lossy().into_owned()),
        });
    }
    entries.sort_by_key(|entry| entry.local_port);
    entries
}

#[tauri::command]
pub async fn system_list_ports() -> Result<Vec<PortEntry>, String> {
    tauri::async_runtime::spawn_blocking(list_ports_blocking)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn system_list_processes() -> Result<ProcessListResult, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut system = System::new_all();
        std::thread::sleep(std::time::Duration::from_millis(120));
        system.refresh_all();
        let entries = system
            .processes()
            .values()
            .map(|process| ProcessEntry {
                pid: process.pid().as_u32(),
                parent_pid: process.parent().map(|pid| pid.as_u32()),
                name: process.name().to_string_lossy().into_owned(),
                path: process
                    .exe()
                    .map(|path| path.to_string_lossy().into_owned()),
                user: None,
                command_line: Some(
                    process
                        .cmd()
                        .iter()
                        .map(|value| value.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
                rss_bytes: process.memory(),
                private_bytes: process.memory(),
                virtual_bytes: process.virtual_memory(),
                cpu_percent: process.cpu_usage(),
                uptime_seconds: process.run_time() as i64,
                thread_count: -1,
            })
            .collect();
        ProcessListResult {
            entries,
            captured_at: now(),
            backend: "sysinfo".to_owned(),
            warning: None,
        }
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn system_get_memory() -> Result<SystemMemoryInfo, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut system = System::new_all();
        system.refresh_memory();
        SystemMemoryInfo {
            total_bytes: system.total_memory(),
            used_bytes: system.used_memory(),
            free_bytes: system.free_memory(),
            available_bytes: system.available_memory(),
            cached_bytes: 0,
            compressed_bytes: 0,
            swap_total_bytes: system.total_swap(),
            swap_used_bytes: system.used_swap(),
            captured_at: now(),
            backend: "sysinfo".to_owned(),
            warning: None,
        }
    })
    .await
    .map_err(|error| error.to_string())
}

fn protected_pid(pid: u32, current_pid: u32) -> Option<&'static str> {
    if pid == 0 {
        Some("拒绝结束 PID 0")
    } else if cfg!(windows) && pid == 4 {
        Some("拒绝结束 Windows System PID 4")
    } else if pid == current_pid {
        Some("拒绝结束当前应用进程")
    } else {
        None
    }
}

fn kill_one(pid: u32, force: bool, current_pid: u32) -> KillResult {
    if let Some(message) = protected_pid(pid, current_pid) {
        return KillResult {
            pid,
            success: false,
            message: Some(message.to_owned()),
        };
    }
    let result = if cfg!(windows) {
        let mut args = vec!["/PID".to_owned(), pid.to_string(), "/T".to_owned()];
        if force {
            args.push("/F".to_owned());
        }
        output(
            "taskkill",
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
        )
    } else {
        output(
            "kill",
            &[if force { "-9" } else { "-15" }, &pid.to_string()],
        )
    };
    KillResult {
        pid,
        success: result.is_ok(),
        message: result.err(),
    }
}

#[tauri::command]
pub async fn system_kill_processes(pids: Vec<u32>, force: bool) -> Result<Vec<KillResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut seen = HashSet::new();
        let current_pid = std::process::id();
        pids.into_iter()
            .filter(|pid| seen.insert(*pid))
            .map(|pid| kill_one(pid, force, current_pid))
            .collect()
    })
    .await
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ipv4_ipv6_and_wildcard_endpoints() {
        assert_eq!(split_endpoint("127.0.0.1:8080"), ("127.0.0.1".into(), 8080));
        assert_eq!(split_endpoint("[::1]:443"), ("::1".into(), 443));
        assert_eq!(split_endpoint("*:*"), ("*".into(), 0));
    }

    #[test]
    fn protects_unsafe_pids() {
        assert!(protected_pid(0, 99).is_some());
        assert!(protected_pid(99, 99).is_some());
        #[cfg(windows)]
        assert!(protected_pid(4, 99).is_some());
        assert!(protected_pid(100, 99).is_none());
    }
}
