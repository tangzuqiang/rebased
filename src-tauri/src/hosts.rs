use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use sysinfo::{ProcessesToUpdate, System};
use tauri::Manager;
use uuid::Uuid;

const START_MARKER: &str = "# ClosedPort profile start";
const END_MARKER: &str = "# ClosedPort profile end";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mutation {
    success: bool,
    message: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct HostMutation {
    address: String,
    hostnames: Vec<String>,
    comment: String,
    enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostEntry {
    id: String,
    address: String,
    hostnames: Vec<String>,
    comment: String,
    enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostList {
    entries: Vec<HostEntry>,
    path: String,
    captured_at: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostProfile {
    id: String,
    name: String,
    is_active: bool,
    created_at: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn mutation(result: Result<(), String>) -> Mutation {
    match result {
        Ok(()) => Mutation {
            success: true,
            message: None,
        },
        Err(message) => Mutation {
            success: false,
            message: Some(message),
        },
    }
}

fn hosts_path() -> PathBuf {
    if cfg!(windows) {
        env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join(r"System32\drivers\etc\hosts")
    } else {
        PathBuf::from("/etc/hosts")
    }
}

fn format_host(input: &HostMutation) -> Result<String, String> {
    if input.address.trim().is_empty() || input.hostnames.is_empty() {
        return Err("地址和主机名不能为空".into());
    }
    if input.address.contains(['\r', '\n', '#'])
        || input.hostnames.iter().any(|name| {
            name.trim().is_empty()
                || name.contains(['\r', '\n', '#'])
                || name.chars().any(char::is_whitespace)
        })
        || input.comment.contains(['\r', '\n'])
    {
        return Err("hosts 条目包含非法换行、空白或注释符".into());
    }
    Ok(format!(
        "{}{} {}{}",
        if input.enabled {
            ""
        } else {
            "# closedport-disabled "
        },
        input.address.trim(),
        input
            .hostnames
            .iter()
            .map(|name| name.trim())
            .collect::<Vec<_>>()
            .join(" "),
        if input.comment.trim().is_empty() {
            String::new()
        } else {
            format!(" # {}", input.comment.trim())
        }
    ))
}

fn render_hosts(original: &str, entries: &[HostMutation]) -> Result<String, String> {
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut kept = Vec::new();
    let mut inside = false;
    for line in original.lines() {
        match line.trim() {
            START_MARKER => inside = true,
            END_MARKER => inside = false,
            _ if !inside => kept.push(line.to_owned()),
            _ => {}
        }
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    kept.push(String::new());
    kept.push(START_MARKER.to_owned());
    for entry in entries {
        kept.push(format_host(entry)?);
    }
    kept.push(END_MARKER.to_owned());
    let mut rendered = kept.join(newline);
    rendered.push_str(newline);
    Ok(rendered)
}

fn write_hosts_text(content: &str) -> Result<(), String> {
    let mut system = System::new_all();
    system.refresh_processes(ProcessesToUpdate::All, true);
    if system.processes().values().any(|process| {
        process
            .name()
            .to_string_lossy()
            .eq_ignore_ascii_case("Steam++.Accelerator.exe")
    }) {
        return Err("Steam++ 加速器正在接管系统 hosts，请先停止 Hosts 模式后重试".into());
    }
    let path = hosts_path();
    let backup = path.with_file_name("hosts.closedport.bak");
    if !backup.exists() {
        fs::copy(&path, &backup)
            .map_err(|error| format!("无法创建 hosts 备份 {}：{error}", backup.display()))?;
    }
    fs::write(&path, content)
        .map_err(|error| format!("无法写入 hosts（请以管理员身份运行）：{error}"))?;
    let written =
        fs::read_to_string(&path).map_err(|error| format!("写入后无法校验 hosts：{error}"))?;
    if written != content {
        return Err("hosts 写入校验失败，磁盘内容与预期不一致".into());
    }
    thread::sleep(Duration::from_millis(1500));
    let stable =
        fs::read_to_string(&path).map_err(|error| format!("延迟校验 hosts 失败：{error}"))?;
    if stable != content {
        return Err("hosts 保存后被其他程序立即覆盖，请关闭其他 hosts 管理工具后重试".into());
    }
    Ok(())
}

fn old_db_candidates(new_dir: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(parent) = new_dir.parent() {
        candidates.push(parent.join("com.closedport.desktop").join("closedport.db"));
    }
    for root in [env::var_os("APPDATA"), env::var_os("LOCALAPPDATA")]
        .into_iter()
        .flatten()
    {
        let root = PathBuf::from(root);
        candidates.push(root.join("com.closedport.desktop").join("closedport.db"));
        candidates.push(root.join("closedport").join("closedport.db"));
    }
    candidates.sort();
    candidates.dedup();
    candidates
}

fn import_old_db(target: &mut Connection, candidates: &[PathBuf]) -> bool {
    for path in candidates {
        if !path.is_file() {
            continue;
        }
        let Ok(source) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
            continue;
        };
        let exists = source.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('host_profiles','host_entries')",
            [],
            |row| row.get::<_, i64>(0),
        ).unwrap_or_default() == 2;
        if !exists {
            continue;
        }
        let profiles = {
            let Ok(mut statement) =
                source.prepare("SELECT id,name,is_active,created_at FROM host_profiles")
            else {
                continue;
            };
            let Ok(rows) = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            }) else {
                continue;
            };
            let Ok(values) = rows.collect::<Result<Vec<_>, _>>() else {
                continue;
            };
            values
        };
        if profiles.is_empty() {
            continue;
        }
        let entries = {
            let Ok(mut statement) = source.prepare("SELECT id,profile_id,address,hostnames,comment,enabled,sort_order FROM host_entries") else { continue };
            let Ok(rows) = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            }) else {
                continue;
            };
            let Ok(values) = rows.collect::<Result<Vec<_>, _>>() else {
                continue;
            };
            values
        };
        let Ok(transaction) = target.transaction() else {
            continue;
        };
        let copied = (|| -> rusqlite::Result<()> {
            for value in profiles {
                transaction.execute(
                    "INSERT INTO host_profiles(id,name,is_active,created_at) VALUES(?1,?2,?3,?4)",
                    params![value.0, value.1, value.2, value.3],
                )?;
            }
            for value in entries {
                transaction.execute(
                    "INSERT INTO host_entries(id,profile_id,address,hostnames,comment,enabled,sort_order) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![value.0, value.1, value.2, value.3, value.4, value.5, value.6],
                )?;
            }
            Ok(())
        })();
        if copied.is_ok() && transaction.commit().is_ok() {
            return true;
        }
    }
    false
}

fn hosts_db(app: &tauri::AppHandle) -> Result<Connection, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&dir).map_err(|error| format!("无法创建数据目录：{error}"))?;
    let mut connection = Connection::open(dir.join("system-tools.db"))
        .map_err(|error| format!("无法打开 SQLite：{error}"))?;
    connection.execute_batch(
        "PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS host_profiles(
           id TEXT PRIMARY KEY, name TEXT NOT NULL, is_active INTEGER NOT NULL DEFAULT 0,
           created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS host_entries(
           id TEXT PRIMARY KEY, profile_id TEXT NOT NULL, address TEXT NOT NULL,
           hostnames TEXT NOT NULL, comment TEXT NOT NULL DEFAULT '', enabled INTEGER NOT NULL DEFAULT 1,
           sort_order INTEGER NOT NULL DEFAULT 0,
           FOREIGN KEY(profile_id) REFERENCES host_profiles(id) ON DELETE CASCADE
         );",
    ).map_err(|error| format!("初始化 SQLite 失败：{error}"))?;
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM host_profiles", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    if count == 0 && !import_old_db(&mut connection, &old_db_candidates(&dir)) {
        connection.execute(
            "INSERT INTO host_profiles(id,name,is_active,created_at) VALUES(?1,'默认配置',0,?2)",
            params![Uuid::new_v4().to_string(), now() as i64],
        ).map_err(|error| error.to_string())?;
    }
    Ok(connection)
}

fn resolve_profile(connection: &Connection, profile_id: Option<String>) -> Result<String, String> {
    if let Some(id) = profile_id {
        let exists: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM host_profiles WHERE id=?1",
                [&id],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;
        if exists > 0 {
            return Ok(id);
        }
    }
    connection
        .query_row(
            "SELECT id FROM host_profiles ORDER BY is_active DESC,created_at ASC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .map_err(|error| format!("没有可用的 hosts 配置：{error}"))
}

#[tauri::command]
pub fn hosts_list_profiles(app: tauri::AppHandle) -> Result<Vec<HostProfile>, String> {
    let connection = hosts_db(&app)?;
    let mut statement = connection.prepare("SELECT id,name,is_active,created_at FROM host_profiles ORDER BY is_active DESC,created_at ASC").map_err(|error| error.to_string())?;
    let profiles = statement
        .query_map([], |row| {
            Ok(HostProfile {
                id: row.get(0)?,
                name: row.get(1)?,
                is_active: row.get::<_, i64>(2)? != 0,
                created_at: row.get::<_, i64>(3)? as u64,
            })
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(profiles)
}

#[tauri::command]
pub fn hosts_create_profile(app: tauri::AppHandle, name: String) -> Result<HostProfile, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("配置名称不能为空".into());
    }
    let connection = hosts_db(&app)?;
    let profile = HostProfile {
        id: Uuid::new_v4().to_string(),
        name: name.into(),
        is_active: false,
        created_at: now(),
    };
    connection
        .execute(
            "INSERT INTO host_profiles(id,name,is_active,created_at) VALUES(?1,?2,0,?3)",
            params![profile.id, profile.name, profile.created_at as i64],
        )
        .map_err(|error| error.to_string())?;
    Ok(profile)
}

#[tauri::command]
pub fn hosts_rename_profile(app: tauri::AppHandle, id: String, name: String) -> Mutation {
    mutation((|| {
        let name = name.trim();
        if name.is_empty() {
            return Err("配置名称不能为空".into());
        }
        let connection = hosts_db(&app)?;
        if connection
            .execute(
                "UPDATE host_profiles SET name=?1 WHERE id=?2",
                params![name, id],
            )
            .map_err(|error| error.to_string())?
            == 0
        {
            return Err("配置不存在".into());
        }
        Ok(())
    })())
}

#[tauri::command]
pub fn hosts_delete_profile(app: tauri::AppHandle, id: String) -> Mutation {
    mutation((|| {
        let connection = hosts_db(&app)?;
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM host_profiles", [], |row| row.get(0))
            .map_err(|error| error.to_string())?;
        if count <= 1 {
            return Err("至少保留一套配置".into());
        }
        let active: i64 = connection
            .query_row(
                "SELECT is_active FROM host_profiles WHERE id=?1",
                [&id],
                |row| row.get(0),
            )
            .map_err(|_| "配置不存在".to_string())?;
        if active != 0 {
            return Err("当前已应用的配置不能删除".into());
        }
        connection
            .execute("DELETE FROM host_profiles WHERE id=?1", [id])
            .map_err(|error| error.to_string())?;
        Ok(())
    })())
}

#[tauri::command]
pub fn hosts_list(app: tauri::AppHandle, profile_id: Option<String>) -> Result<HostList, String> {
    let connection = hosts_db(&app)?;
    let profile = resolve_profile(&connection, profile_id)?;
    let mut statement = connection.prepare("SELECT id,address,hostnames,comment,enabled FROM host_entries WHERE profile_id=?1 ORDER BY sort_order,rowid").map_err(|error| error.to_string())?;
    let entries = statement
        .query_map([profile], |row| {
            let names: String = row.get(2)?;
            Ok(HostEntry {
                id: row.get(0)?,
                address: row.get(1)?,
                hostnames: serde_json::from_str(&names).unwrap_or_default(),
                comment: row.get(3)?,
                enabled: row.get::<_, i64>(4)? != 0,
            })
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(HostList {
        entries,
        path: hosts_path().to_string_lossy().into_owned(),
        captured_at: now(),
    })
}

fn save_entries(
    app: &tauri::AppHandle,
    profile_id: Option<String>,
    inputs: Vec<HostMutation>,
) -> Result<(), String> {
    for input in &inputs {
        format_host(input)?;
    }
    let mut connection = hosts_db(app)?;
    let profile = resolve_profile(&connection, profile_id)?;
    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;
    let start: i64 = transaction
        .query_row(
            "SELECT COALESCE(MAX(sort_order),-1)+1 FROM host_entries WHERE profile_id=?1",
            [&profile],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    for (index, input) in inputs.iter().enumerate() {
        transaction.execute(
            "INSERT INTO host_entries(id,profile_id,address,hostnames,comment,enabled,sort_order) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![Uuid::new_v4().to_string(), profile, input.address.trim(), serde_json::to_string(&input.hostnames).unwrap(), input.comment.trim(), input.enabled as i32, start + index as i64],
        ).map_err(|error| error.to_string())?;
    }
    transaction.commit().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn hosts_save_many(
    app: tauri::AppHandle,
    profile_id: Option<String>,
    inputs: Vec<HostMutation>,
) -> Mutation {
    mutation(save_entries(&app, profile_id, inputs))
}

#[tauri::command]
pub fn hosts_save(
    app: tauri::AppHandle,
    profile_id: Option<String>,
    id: Option<String>,
    input: HostMutation,
) -> Mutation {
    mutation((|| {
        format_host(&input)?;
        let connection = hosts_db(&app)?;
        let profile = resolve_profile(&connection, profile_id)?;
        if let Some(id) = id {
            if connection.execute(
                "UPDATE host_entries SET address=?1,hostnames=?2,comment=?3,enabled=?4 WHERE id=?5 AND profile_id=?6",
                params![input.address.trim(), serde_json::to_string(&input.hostnames).unwrap(), input.comment.trim(), input.enabled as i32, id, profile],
            ).map_err(|error| error.to_string())? == 0 { return Err("配置条目不存在".into()); }
        } else {
            save_entries(&app, Some(profile), vec![input])?;
        }
        Ok(())
    })())
}

#[tauri::command]
pub fn hosts_delete(app: tauri::AppHandle, profile_id: Option<String>, id: String) -> Mutation {
    mutation((|| {
        let connection = hosts_db(&app)?;
        let profile = resolve_profile(&connection, profile_id)?;
        if connection
            .execute(
                "DELETE FROM host_entries WHERE id=?1 AND profile_id=?2",
                params![id, profile],
            )
            .map_err(|error| error.to_string())?
            == 0
        {
            return Err("配置条目不存在".into());
        }
        Ok(())
    })())
}

#[tauri::command]
pub async fn hosts_activate_profile(app: tauri::AppHandle, id: String) -> Result<Mutation, String> {
    tauri::async_runtime::spawn_blocking(move || mutation((|| {
        let mut connection = hosts_db(&app)?;
        let profile = resolve_profile(&connection, Some(id))?;
        let inputs = {
            let mut statement = connection.prepare("SELECT address,hostnames,comment,enabled FROM host_entries WHERE profile_id=?1 ORDER BY sort_order,rowid").map_err(|error| error.to_string())?;
            let inputs = statement.query_map([&profile], |row| {
                let names: String = row.get(1)?;
                Ok(HostMutation {
                    address: row.get(0)?,
                    hostnames: serde_json::from_str(&names).unwrap_or_default(),
                    comment: row.get(2)?,
                    enabled: row.get::<_, i64>(3)? != 0,
                })
            }).map_err(|error| error.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
            inputs
        };
        let old = fs::read_to_string(hosts_path()).map_err(|error| format!("无法读取 hosts 文件：{error}"))?;
        write_hosts_text(&render_hosts(&old, &inputs)?)?;
        let transaction = connection.transaction().map_err(|error| error.to_string())?;
        transaction.execute("UPDATE host_profiles SET is_active=0", []).map_err(|error| error.to_string())?;
        transaction.execute("UPDATE host_profiles SET is_active=1 WHERE id=?1", [profile]).map_err(|error| error.to_string())?;
        transaction.commit().map_err(|error| error.to_string())?;
        Ok(())
    })())).await.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(address: &str) -> HostMutation {
        HostMutation {
            address: address.into(),
            hostnames: vec!["example.test".into()],
            comment: "managed".into(),
            enabled: true,
        }
    }

    #[test]
    fn renders_profile_with_original_newlines() {
        let rendered = render_hosts("127.0.0.1 localhost\r\n", &[entry("10.0.0.1")]).unwrap();
        assert!(rendered.contains("\r\n# ClosedPort profile start\r\n"));
        assert!(rendered.contains("10.0.0.1 example.test # managed"));
    }

    #[test]
    fn replaces_existing_marker_block_only() {
        let original =
            "before\n# ClosedPort profile start\n1.1.1.1 old\n# ClosedPort profile end\nafter\n";
        let rendered = render_hosts(original, &[entry("2.2.2.2")]).unwrap();
        assert!(rendered.contains("before\nafter"));
        assert!(!rendered.contains("1.1.1.1 old"));
        assert_eq!(rendered.matches(START_MARKER).count(), 1);
        assert_eq!(rendered.matches(END_MARKER).count(), 1);
    }
}
