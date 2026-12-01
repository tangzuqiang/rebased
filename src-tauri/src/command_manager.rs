use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use sysinfo::{Pid, ProcessesToUpdate, System};
use tauri::{Emitter, Manager, State};
use uuid::Uuid;

fn default_true() -> bool {
    true
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mutation {
    success: bool,
    message: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ManagedCommand {
    id: String,
    name: String,
    command: String,
    #[serde(default)]
    cwd: String,
    #[serde(default = "default_true")]
    kill_before_start: bool,
    created_at: u64,
    updated_at: u64,
    last_pid: Option<u32>,
    last_pid_start: Option<u64>,
    last_started_at: Option<u64>,
    last_exited_at: Option<u64>,
    last_exit_code: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandInput {
    name: String,
    command: String,
    #[serde(default)]
    cwd: String,
    #[serde(default = "default_true")]
    kill_before_start: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandView {
    #[serde(flatten)]
    command: ManagedCommand,
    running: bool,
    pid: Option<u32>,
    run_id: Option<String>,
    started_at: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandActionResult {
    id: String,
    success: bool,
    message: Option<String>,
    pid: Option<u32>,
    run_id: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CommandEvent {
    command_id: String,
    run_id: String,
    r#type: &'static str,
    data: String,
    timestamp: u64,
    pid: Option<u32>,
    exit_code: Option<i32>,
}

struct Running {
    run_id: String,
    pid: u32,
    pid_start: Option<u64>,
    started_at: u64,
    child: Arc<Mutex<Child>>,
}

#[derive(Default)]
pub struct CommandManagerState {
    running: Mutex<HashMap<String, Running>>,
    store: Mutex<()>,
}

fn store_path(app: &tauri::AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("system-commands.json")
}

fn old_store_candidates(new_path: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = new_path.parent() {
        candidates.push(dir.join("batch_commands.json"));
        if let Some(parent) = dir.parent() {
            candidates.push(
                parent
                    .join("com.closedport.desktop")
                    .join("batch_commands.json"),
            );
        }
    }
    for root in [env::var_os("APPDATA"), env::var_os("LOCALAPPDATA")]
        .into_iter()
        .flatten()
    {
        let root = PathBuf::from(root);
        candidates.push(
            root.join("com.closedport.desktop")
                .join("batch_commands.json"),
        );
        candidates.push(root.join("closedport").join("batch_commands.json"));
    }
    candidates.sort();
    candidates.dedup();
    candidates
}

fn parse_commands(path: &Path) -> Option<Vec<ManagedCommand>> {
    fs::read_to_string(path)
        .ok()
        .and_then(|value| serde_json::from_str(&value).ok())
}

fn write_path(path: &Path, items: &[ManagedCommand]) -> Result<(), String> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    }
    fs::write(
        path,
        serde_json::to_vec_pretty(items).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

fn read_all(app: &tauri::AppHandle) -> Vec<ManagedCommand> {
    let path = store_path(app);
    if let Some(current) = parse_commands(&path) {
        return current;
    }
    for old in old_store_candidates(&path) {
        if old == path {
            continue;
        }
        if let Some(items) = parse_commands(&old).filter(|items| !items.is_empty()) {
            let _ = write_path(&path, &items);
            return items;
        }
    }
    Vec::new()
}

fn read_all_locked(app: &tauri::AppHandle, state: &CommandManagerState) -> Vec<ManagedCommand> {
    let _guard = state.store.lock();
    read_all(app)
}

fn modify<T>(
    app: &tauri::AppHandle,
    state: &CommandManagerState,
    update: impl FnOnce(&mut Vec<ManagedCommand>) -> T,
) -> Result<T, String> {
    let _guard = state.store.lock();
    let mut items = read_all(app);
    let result = update(&mut items);
    write_path(&store_path(app), &items)?;
    Ok(result)
}

fn reorder_items(items: &mut Vec<ManagedCommand>, ids: &[String]) -> Result<(), String> {
    if ids.len() != items.len() {
        return Err("排序列表必须包含全部命令 ID".into());
    }
    let mut seen = HashSet::with_capacity(ids.len());
    for id in ids {
        if !seen.insert(id.as_str()) {
            return Err(format!("排序列表包含重复 ID：{id}"));
        }
    }
    let current: HashSet<_> = items.iter().map(|item| item.id.as_str()).collect();
    if let Some(id) = ids.iter().find(|id| !current.contains(id.as_str())) {
        return Err(format!("排序列表包含未知 ID：{id}"));
    }
    let order: HashMap<_, _> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index))
        .collect();
    items.sort_by_key(|item| order.get(item.id.as_str()).copied().unwrap_or(usize::MAX));
    Ok(())
}

fn emit(app: &tauri::AppHandle, command_id: &str, run_id: &str, kind: &'static str, data: String) {
    let _ = app.emit(
        "command-manager-event",
        CommandEvent {
            command_id: command_id.into(),
            run_id: run_id.into(),
            r#type: kind,
            data,
            timestamp: now(),
            pid: None,
            exit_code: None,
        },
    );
}

fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(value) => value.to_owned(),
        Err(_) if cfg!(windows) => encoding_rs::GBK.decode(bytes).0.into_owned(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn process_start(pid: u32) -> Option<u64> {
    let mut system = System::new();
    let pid = Pid::from_u32(pid);
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    system.process(pid).map(|process| process.start_time())
}

fn is_same_process(pid: u32, recorded_start: Option<u64>) -> bool {
    matches!((process_start(pid), recorded_start), (Some(actual), Some(expected)) if actual.abs_diff(expected) <= 1)
}

fn pid_is_safe(pid: u32, current_pid: u32) -> bool {
    pid != 0 && pid != current_pid && (!cfg!(windows) || pid != 4)
}

fn output(command: &str, args: &[&str]) -> Result<(), String> {
    let mut command = Command::new(command);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let result = command.output().map_err(|error| error.to_string())?;
    if result.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&result.stderr).trim().into())
    }
}

fn kill_tree(pid: u32) -> Result<(), String> {
    if !pid_is_safe(pid, std::process::id()) {
        return Err("拒绝结束受保护进程".into());
    }
    #[cfg(windows)]
    {
        output("taskkill", &["/PID", &pid.to_string(), "/T", "/F"])
    }
    #[cfg(not(windows))]
    {
        output("kill", &["-TERM", &format!("-{pid}")])
            .or_else(|_| output("kill", &["-KILL", &pid.to_string()]))
    }
}

fn wait_gone(pid: u32, child: Option<&Arc<Mutex<Child>>>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let gone = match child {
            Some(child) => !matches!(child.lock().try_wait(), Ok(None)),
            None => process_start(pid).is_none(),
        };
        if gone {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn kill_existing(state: &CommandManagerState, item: &ManagedCommand) -> Option<u32> {
    let managed = state
        .running
        .lock()
        .get(&item.id)
        .map(|running| (running.pid, running.pid_start, running.child.clone()));
    if let Some((pid, start, child)) = managed {
        if pid_is_safe(pid, std::process::id())
            && is_same_process(pid, start)
            && matches!(child.lock().try_wait(), Ok(None))
        {
            let _ = kill_tree(pid);
            if matches!(child.lock().try_wait(), Ok(None)) {
                let _ = child.lock().kill();
            }
            wait_gone(pid, Some(&child), Duration::from_secs(5));
            return Some(pid);
        }
    }
    let pid = item.last_pid?;
    if !pid_is_safe(pid, std::process::id()) || !is_same_process(pid, item.last_pid_start) {
        return None;
    }
    let _ = kill_tree(pid);
    wait_gone(pid, None, Duration::from_secs(5));
    Some(pid)
}

fn shell_command(item: &ManagedCommand) -> Command {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("cmd.exe");
        command.arg("/D").arg("/S").arg("/C");
        command.raw_arg(format!("\"{}\"", item.command));
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        use std::os::unix::process::CommandExt;
        let mut command = Command::new("sh");
        command.args(["-c", &item.command]).process_group(0);
        command
    };
    if !item.cwd.trim().is_empty() {
        command.current_dir(item.cwd.trim());
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn pipe_lines(
    app: tauri::AppHandle,
    command_id: String,
    run_id: String,
    kind: &'static str,
    stream: impl Read + Send + 'static,
) {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => emit(
                    &app,
                    &command_id,
                    &run_id,
                    kind,
                    decode(&buffer).trim_end_matches(['\r', '\n']).to_owned(),
                ),
            }
        }
    });
}

fn failed(id: &str, message: impl Into<String>) -> CommandActionResult {
    CommandActionResult {
        id: id.into(),
        success: false,
        message: Some(message.into()),
        pid: None,
        run_id: None,
    }
}

fn start_one(
    app: &tauri::AppHandle,
    state: &CommandManagerState,
    id: &str,
    restart: bool,
) -> CommandActionResult {
    let Some(item) = read_all_locked(app, state)
        .into_iter()
        .find(|item| item.id == id)
    else {
        return failed(id, "命令不存在");
    };
    let already_running = state
        .running
        .lock()
        .get(id)
        .is_some_and(|running| matches!(running.child.lock().try_wait(), Ok(None)));
    if already_running && !restart && !item.kill_before_start {
        return failed(id, "命令正在运行中");
    }
    let run_id = Uuid::new_v4().to_string();
    if restart || item.kill_before_start {
        if let Some(pid) = kill_existing(state, &item) {
            emit(
                app,
                id,
                &run_id,
                "system",
                format!("已结束旧进程树 PID {pid}"),
            );
        }
    }
    let mut child = match shell_command(&item).spawn() {
        Ok(child) => child,
        Err(error) => return failed(id, format!("启动失败：{error}")),
    };
    let pid = child.id();
    let started_at = now();
    let pid_start = process_start(pid);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(child));
    state.running.lock().insert(
        id.into(),
        Running {
            run_id: run_id.clone(),
            pid,
            pid_start,
            started_at,
            child: child.clone(),
        },
    );
    let _ = modify(app, state, |items| {
        if let Some(value) = items.iter_mut().find(|value| value.id == id) {
            value.last_pid = Some(pid);
            value.last_pid_start = pid_start;
            value.last_started_at = Some(started_at);
            value.last_exited_at = None;
            value.last_exit_code = None;
        }
    });
    let _ = app.emit(
        "command-manager-event",
        CommandEvent {
            command_id: id.into(),
            run_id: run_id.clone(),
            r#type: "start",
            // 不把完整命令写入日志事件，避免命令中携带的令牌或密码
            // 被日志面板长期保留。命令内容仍可在配置表中查看。
            data: "命令已启动".into(),
            timestamp: started_at,
            pid: Some(pid),
            exit_code: None,
        },
    );
    if let Some(stdout) = stdout {
        pipe_lines(app.clone(), id.into(), run_id.clone(), "stdout", stdout);
    }
    if let Some(stderr) = stderr {
        pipe_lines(app.clone(), id.into(), run_id.clone(), "stderr", stderr);
    }
    let app_clone = app.clone();
    let command_id = id.to_owned();
    let thread_run_id = run_id.clone();
    thread::spawn(move || {
        let status = loop {
            if let Ok(Some(status)) = child.lock().try_wait() {
                break status;
            }
            thread::sleep(Duration::from_millis(200));
        };
        let state = app_clone.state::<CommandManagerState>();
        {
            let mut running = state.running.lock();
            if running
                .get(&command_id)
                .is_some_and(|running| running.run_id == thread_run_id)
            {
                running.remove(&command_id);
            }
        }
        let code = status.code();
        let _ = modify(&app_clone, &state, |items| {
            if let Some(value) = items
                .iter_mut()
                .find(|value| value.id == command_id && value.last_pid == Some(pid))
            {
                value.last_exited_at = Some(now());
                value.last_exit_code = code;
            }
        });
        let _ = app_clone.emit(
            "command-manager-event",
            CommandEvent {
                command_id,
                run_id: thread_run_id,
                r#type: "exit",
                data: String::new(),
                timestamp: now(),
                pid: Some(pid),
                exit_code: code,
            },
        );
    });
    CommandActionResult {
        id: id.into(),
        success: true,
        message: None,
        pid: Some(pid),
        run_id: Some(run_id),
    }
}

fn stop_one(app: &tauri::AppHandle, state: &CommandManagerState, id: &str) -> CommandActionResult {
    let item = read_all_locked(app, state)
        .into_iter()
        .find(|item| item.id == id);
    let killed = item.as_ref().and_then(|item| kill_existing(state, item));
    if let Some(pid) = killed {
        let run_id = state
            .running
            .lock()
            .get(id)
            .map(|running| running.run_id.clone())
            .unwrap_or_default();
        emit(
            app,
            id,
            &run_id,
            "system",
            format!("已结束进程树 PID {pid}"),
        );
    }
    CommandActionResult {
        id: id.into(),
        success: item.is_some(),
        message: match (&item, killed) {
            (None, _) => Some("命令不存在".into()),
            (Some(_), None) => Some("进程未在运行或 PID 已被复用".into()),
            _ => None,
        },
        pid: killed,
        run_id: None,
    }
}

fn run_parallel(
    ids: Vec<String>,
    action: impl Fn(&str) -> CommandActionResult + Send + Sync,
) -> Vec<CommandActionResult> {
    thread::scope(|scope| {
        let action = &action;
        let handles: Vec<_> = ids
            .iter()
            .map(|id| scope.spawn(move || action(id)))
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    })
}

#[tauri::command]
pub fn command_list(app: tauri::AppHandle, state: State<CommandManagerState>) -> Vec<CommandView> {
    let commands = read_all_locked(&app, &state);
    let running = state.running.lock();
    commands
        .into_iter()
        .map(|command| {
            let active = running.get(&command.id);
            CommandView {
                running: active.is_some(),
                pid: active.map(|value| value.pid),
                run_id: active.map(|value| value.run_id.clone()),
                started_at: active.map(|value| value.started_at),
                command,
            }
        })
        .collect()
}

fn new_command(input: CommandInput, timestamp: u64) -> ManagedCommand {
    ManagedCommand {
        id: Uuid::new_v4().to_string(),
        name: input.name,
        command: input.command,
        cwd: input.cwd,
        kill_before_start: input.kill_before_start,
        created_at: timestamp,
        updated_at: timestamp,
        last_pid: None,
        last_pid_start: None,
        last_started_at: None,
        last_exited_at: None,
        last_exit_code: None,
    }
}

fn save_item(
    items: &mut Vec<ManagedCommand>,
    id: Option<String>,
    input: CommandInput,
    timestamp: u64,
) {
    match id.and_then(|id| items.iter_mut().find(|item| item.id == id)) {
        Some(item) => {
            item.name = input.name;
            item.command = input.command;
            item.cwd = input.cwd;
            item.kill_before_start = input.kill_before_start;
            item.updated_at = timestamp;
        }
        None => items.push(new_command(input, timestamp)),
    }
}

fn save_many_items(
    items: &mut Vec<ManagedCommand>,
    ids: &[String],
    inputs: Vec<CommandInput>,
    timestamp: u64,
) -> Result<(), String> {
    if inputs.is_empty() || inputs.iter().any(|input| input.command.trim().is_empty()) {
        return Err("命令不能为空".into());
    }
    let mut seen = HashSet::new();
    if let Some(id) = ids.iter().find(|id| !seen.insert(id.as_str())) {
        return Err(format!("重复的命令 ID：{id}"));
    }
    let positions = ids
        .iter()
        .map(|id| {
            items
                .iter()
                .position(|item| item.id == *id)
                .ok_or_else(|| format!("找不到命令：{id}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let update_count = positions.len().min(inputs.len());
    let mut inputs = inputs.into_iter();
    for position in positions.into_iter().take(update_count) {
        let input = inputs.next().expect("已验证批量命令数量");
        let item = &mut items[position];
        item.name = input.name;
        item.command = input.command;
        item.cwd = input.cwd;
        item.kill_before_start = input.kill_before_start;
        item.updated_at = timestamp;
    }
    for input in inputs {
        items.push(new_command(input, timestamp));
    }
    Ok(())
}

fn delete_items(items: &mut Vec<ManagedCommand>, ids: &[String]) {
    items.retain(|item| !ids.contains(&item.id));
}

#[tauri::command]
pub fn command_save(
    app: tauri::AppHandle,
    state: State<CommandManagerState>,
    id: Option<String>,
    input: CommandInput,
) -> Mutation {
    if input.command.trim().is_empty() {
        return Mutation {
            success: false,
            message: Some("命令不能为空".into()),
        };
    }
    let timestamp = now();
    match modify(&app, &state, |items| save_item(items, id, input, timestamp)) {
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

#[tauri::command]
pub fn command_save_many(
    app: tauri::AppHandle,
    state: State<CommandManagerState>,
    ids: Vec<String>,
    inputs: Vec<CommandInput>,
) -> Mutation {
    let timestamp = now();
    let result = modify(&app, &state, |items| {
        save_many_items(items, &ids, inputs, timestamp)
    })
    .and_then(|result| result);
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

#[tauri::command]
pub fn command_delete(
    app: tauri::AppHandle,
    state: State<CommandManagerState>,
    ids: Vec<String>,
) -> Mutation {
    if ids.iter().any(|id| state.running.lock().contains_key(id)) {
        return Mutation {
            success: false,
            message: Some("请先结束正在运行的命令".into()),
        };
    }
    match modify(&app, &state, |items| delete_items(items, &ids)) {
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

#[tauri::command]
pub fn command_reorder(
    app: tauri::AppHandle,
    state: State<CommandManagerState>,
    ids: Vec<String>,
) -> Mutation {
    let result = modify(&app, &state, |items| reorder_items(items, &ids)).and_then(|result| result);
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

#[tauri::command]
pub async fn command_start(
    app: tauri::AppHandle,
    ids: Vec<String>,
    restart: bool,
) -> Result<Vec<CommandActionResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<CommandManagerState>();
        run_parallel(ids, |id| start_one(&app, &state, id, restart))
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn command_stop(
    app: tauri::AppHandle,
    ids: Vec<String>,
) -> Result<Vec<CommandActionResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<CommandManagerState>();
        run_parallel(ids, |id| stop_one(&app, &state, id))
    })
    .await
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(id: &str) -> ManagedCommand {
        ManagedCommand {
            id: id.into(),
            name: id.into(),
            command: format!("run-{id}"),
            cwd: String::new(),
            kill_before_start: true,
            created_at: 0,
            updated_at: 0,
            last_pid: None,
            last_pid_start: None,
            last_started_at: None,
            last_exited_at: None,
            last_exit_code: None,
        }
    }

    #[test]
    fn reorders_only_complete_permutations() {
        let mut items = vec![command("a"), command("b"), command("c")];
        reorder_items(&mut items, &["c".into(), "a".into(), "b".into()]).unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["c", "a", "b"]
        );
        assert!(reorder_items(&mut items, &["a".into(), "a".into(), "c".into()]).is_err());
        assert!(reorder_items(&mut items, &["a".into(), "missing".into(), "c".into()]).is_err());
    }

    #[test]
    fn command_creation_initializes_runtime_fields() {
        let item = new_command(
            CommandInput {
                name: "test".into(),
                command: "echo ok".into(),
                cwd: String::new(),
                kill_before_start: true,
            },
            42,
        );
        assert_eq!(item.created_at, 42);
        assert_eq!(item.updated_at, 42);
        assert!(item.last_pid.is_none());
    }

    #[test]
    fn saves_updates_and_deletes_commands() {
        let mut items = Vec::new();
        save_item(
            &mut items,
            None,
            CommandInput {
                name: "first".into(),
                command: "echo first".into(),
                cwd: String::new(),
                kill_before_start: true,
            },
            1,
        );
        let id = items[0].id.clone();
        save_item(
            &mut items,
            Some(id.clone()),
            CommandInput {
                name: "updated".into(),
                command: "echo updated".into(),
                cwd: "work".into(),
                kill_before_start: false,
            },
            2,
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "updated");
        assert_eq!(items[0].updated_at, 2);
        delete_items(&mut items, &[id]);
        assert!(items.is_empty());
    }

    #[test]
    fn bulk_edit_updates_selected_and_appends_extra_commands() {
        let mut items = vec![command("a"), command("b"), command("c")];
        let input = |name: &str| CommandInput {
            name: name.into(),
            command: format!("run-{name}"),
            cwd: "work".into(),
            kill_before_start: false,
        };
        save_many_items(
            &mut items,
            &["a".into(), "c".into()],
            vec![input("A"), input("C"), input("D")],
            9,
        )
        .unwrap();
        assert_eq!(items[0].name, "A");
        assert_eq!(items[1].name, "b");
        assert_eq!(items[2].name, "C");
        assert_eq!(items[3].name, "D");
        assert_eq!(items[3].created_at, 9);
    }

    #[test]
    fn pid_guard_rejects_system_and_current_processes() {
        assert!(!pid_is_safe(0, 100));
        assert!(!pid_is_safe(100, 100));
        #[cfg(windows)]
        assert!(!pid_is_safe(4, 100));
        assert!(pid_is_safe(101, 100));
    }
}
