//! Agent support: a local Unix-socket control service plus an MCP stdio bridge.
//!
//! The running Capella process owns one socket and one window. Because command
//! invocations use a non-unique GApplication, several Capella processes can be
//! active at once; each has its own socket, and an active-pid file records the
//! window that most recently had focus.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use gtk4 as gtk;
use gtk4::prelude::*;
use libadwaita as adw;
use serde_json::{Value, json};
use vte4 as vte;
use vte4::prelude::*;

use crate::{App, CURRENT_APP, terminal_directory};

const APP_NAME: &str = "capella";
const JSON_RPC_VERSION: &str = "2.0";
const AGENT_PROTOCOL_VERSION: i64 = 1;
const ACTIVE_FILE_NAME: &str = "sirius-capella.active";
const SOCKET_PREFIX: &str = "sirius-capella-";
const SOCKET_SUFFIX: &str = ".sock";
const SOCKET_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_RETRY_TIMEOUT: Duration = Duration::from_secs(2);
const CONNECT_RETRY_INTERVAL: Duration = Duration::from_millis(100);
const DEFAULT_READ_MAX_LINES: usize = 200;
const MAX_READ_MAX_LINES: usize = 2000;
const MAX_RESULT_BYTES: usize = 64 * 1024;

static AGENT_STARTED: AtomicBool = AtomicBool::new(false);

/// One real Capella tab plus the stable id agents use to address it.
pub(crate) struct AgentTab {
    pub(crate) id: u64,
    pub(crate) terminal: vte::Terminal,
    pub(crate) page: adw::TabPage,
}

impl Clone for AgentTab {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            terminal: self.terminal.clone(),
            page: self.page.clone(),
        }
    }
}

fn runtime_directory() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn active_file_path_in(runtime: &Path) -> PathBuf {
    runtime.join(ACTIVE_FILE_NAME)
}

fn instance_socket_name(pid: u32) -> String {
    format!("{SOCKET_PREFIX}{pid}{SOCKET_SUFFIX}")
}

fn instance_socket_path_in(runtime: &Path, pid: u32) -> PathBuf {
    runtime.join(instance_socket_name(pid))
}

pub fn socket_path() -> PathBuf {
    if let Some(path) = std::env::var_os("SIRIUS_AGENT_SOCKET") {
        return PathBuf::from(path);
    }
    instance_socket_path_in(&runtime_directory(), std::process::id())
}

fn active_file_path() -> PathBuf {
    active_file_path_in(&runtime_directory())
}

fn parse_pid(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() || !text.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    text.parse::<u32>().ok().filter(|pid| *pid > 0)
}

fn read_active_pid_in(runtime: &Path) -> Option<u32> {
    fs::read_to_string(active_file_path_in(runtime))
        .ok()
        .as_deref()
        .and_then(parse_pid)
}

fn write_active_pid_in(runtime: &Path, pid: u32) -> Result<(), String> {
    let path = active_file_path_in(runtime);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "could not create agent runtime directory {}: {error}",
                parent.display()
            )
        })?;
    }
    let temporary = runtime.join(format!("{ACTIVE_FILE_NAME}.{pid}.tmp"));
    fs::write(&temporary, format!("{pid}\n"))
        .map_err(|error| format!("could not write {}: {error}", temporary.display()))?;
    if let Err(error) = fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600)) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("could not secure {}: {error}", temporary.display()));
    }
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("could not replace {}: {error}", path.display()));
    }
    Ok(())
}

fn clear_active_if_pid_in(runtime: &Path, pid: u32) -> bool {
    let path = active_file_path_in(runtime);
    let Ok(contents) = fs::read_to_string(&path) else {
        return false;
    };
    if parse_pid(&contents) != Some(pid) {
        return false;
    }
    fs::remove_file(path).is_ok()
}

fn instance_sockets_in(runtime: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(runtime) else {
        return Vec::new();
    };
    let mut paths = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let pid = name
                .strip_prefix(SOCKET_PREFIX)?
                .strip_suffix(SOCKET_SUFFIX)?;
            if pid.is_empty() || !pid.chars().all(|character| character.is_ascii_digit()) {
                return None;
            }
            let path = entry.path();
            path.exists().then_some(path)
        })
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

fn resolve_socket_path_in(runtime: &Path, override_path: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = override_path {
        return Ok(path.to_path_buf());
    }
    if let Some(pid) = read_active_pid_in(runtime) {
        let path = instance_socket_path_in(runtime, pid);
        if path.exists() {
            return Ok(path);
        }
    }
    let sockets = instance_sockets_in(runtime);
    match sockets.len() {
        0 => Err(format!(
            "Capella is not running. Open a Capella window before using its agent tools (looked in {}).",
            runtime.display()
        )),
        1 => Ok(sockets[0].clone()),
        count => Err(format!(
            "Multiple Capella windows are running ({count} instance sockets in {}); set SIRIUS_AGENT_SOCKET to choose one or focus the target window.",
            runtime.display()
        )),
    }
}

fn resolve_socket_path() -> Result<PathBuf, String> {
    let override_path = std::env::var_os("SIRIUS_AGENT_SOCKET").map(PathBuf::from);
    resolve_socket_path_in(&runtime_directory(), override_path.as_deref())
}

pub fn start() -> Result<(), String> {
    let path = socket_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "could not create agent socket directory {}: {error}",
                parent.display()
            )
        })?;
    }
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            return Err(format!("agent socket already in use at {}", path.display()));
        }
        let _ = fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path)
        .map_err(|error| format!("could not bind agent socket {}: {error}", path.display()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("could not secure agent socket {}: {error}", path.display()))?;
    let thread = thread::Builder::new()
        .name("capella-agent".into())
        .spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        let _ = thread::Builder::new()
                            .name("capella-agent-client".into())
                            .spawn(move || {
                                let _ = serve_connection(stream);
                            });
                    }
                    Err(error) => eprintln!("capella agent accept failed: {error}"),
                }
            }
        });
    if let Err(error) = thread {
        let _ = fs::remove_file(&path);
        return Err(format!("could not start agent listener: {error}"));
    }
    AGENT_STARTED.store(true, Ordering::SeqCst);
    mark_active();
    Ok(())
}

pub fn mark_active() {
    if !AGENT_STARTED.load(Ordering::SeqCst) {
        return;
    }
    if let Err(error) = write_active_pid_in(&runtime_directory(), std::process::id()) {
        eprintln!("capella: could not record active agent instance: {error}");
    }
}

pub fn shutdown() {
    if !AGENT_STARTED.swap(false, Ordering::SeqCst) {
        return;
    }
    let _ = fs::remove_file(socket_path());
    if !clear_active_if_pid_in(&runtime_directory(), std::process::id()) {
        let active = active_file_path();
        if active.exists() {
            eprintln!(
                "capella: left {} in place because it names another window",
                active.display()
            );
        }
    }
}

fn serve_connection(stream: UnixStream) -> std::io::Result<()> {
    let reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Some(response) = dispatch_on_main_thread(line) else {
            continue;
        };
        writer.write_all(response.as_bytes())?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    Ok(())
}

fn dispatch_on_main_thread(line: String) -> Option<String> {
    let (sender, receiver) = mpsc::sync_channel(1);
    gtk::glib::MainContext::default().invoke(move || {
        let _ = sender.send(handle_line(&line));
    });
    match receiver.recv_timeout(SOCKET_TIMEOUT) {
        Ok(response) => response,
        Err(_) => Some(rpc_error(
            Value::Null,
            -32603,
            "Capella did not answer the agent request".into(),
        )),
    }
}

fn handle_line(line: &str) -> Option<String> {
    let request: Value = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(error) => {
            return Some(rpc_error(
                Value::Null,
                -32700,
                format!("parse error: {error}"),
            ));
        }
    };
    let id = request.get("id").cloned()?;
    let method = request.get("method").and_then(Value::as_str);
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        Some("system.hello") => Ok(json!({
            "app": APP_NAME,
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": AGENT_PROTOCOL_VERSION,
            "capabilities": ["terminals"],
        })),
        Some("agent.describe") => Ok(json!({
            "server": {
                "name": APP_NAME,
                "version": env!("CARGO_PKG_VERSION"),
            },
            "tools": tool_definitions(),
        })),
        Some("agent.call") => Ok(call_tool(&params)),
        Some(other) => Err((-32601, format!("unknown method `{other}`"))),
        None => Err((-32600, "missing method".into())),
    };
    Some(match result {
        Ok(result) => rpc_result(id, result),
        Err((code, message)) => rpc_error(id, code, message),
    })
}

fn rpc_result(id: Value, result: Value) -> String {
    json!({
        "jsonrpc": JSON_RPC_VERSION,
        "id": id,
        "result": result,
    })
    .to_string()
}

fn rpc_error(id: Value, code: i64, message: String) -> String {
    json!({
        "jsonrpc": JSON_RPC_VERSION,
        "id": id,
        "error": { "code": code, "message": message },
    })
    .to_string()
}

fn call_tool(params: &Value) -> Value {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return tool_error("agent.call requires a tool name".into());
    };
    let arguments = params
        .get("arguments")
        .filter(|arguments| !arguments.is_null())
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return tool_error("tool arguments must be a JSON object".into());
    }
    let app = match CURRENT_APP.with(|slot| slot.borrow().clone()) {
        Some(app) => app,
        None => return tool_error("Capella is not ready. Open a Capella window first.".into()),
    };
    match call_app_tool(&app, name, &arguments) {
        Ok(result) => tool_result(result),
        Err(message) => tool_error(message),
    }
}

fn call_app_tool(app: &Rc<App>, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_terminals" => tool_list_terminals(app),
        "get_cwd" => tool_get_cwd(app, args),
        "read_terminal" => tool_read_terminal(app, args),
        "get_selection" => tool_get_selection(app, args),
        "send_input" => tool_send_input(app, args),
        "activate_terminal" => tool_activate_terminal(app, args),
        "new_terminal" => tool_new_terminal(app, args),
        other => Err(format!("unknown tool `{other}`")),
    }
}

fn tool_result(value: Value) -> Value {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
    })
}

fn tool_error(message: String) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true,
    })
}

pub(crate) fn next_tab_id(last: u64) -> u64 {
    last.saturating_add(1).max(1)
}

fn resolve_tab_id(ids: &[u64], active: Option<u64>, requested: Option<u64>) -> Result<u64, String> {
    if let Some(id) = requested {
        if ids.contains(&id) {
            return Ok(id);
        }
        return Err(format!("no terminal with id {id}"));
    }
    active
        .filter(|id| ids.contains(id))
        .ok_or_else(|| "no active terminal".to_string())
}

fn optional_id(args: &Value) -> Result<Option<u64>, String> {
    match args.get("id") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| "`id` must be a non-negative integer".to_string()),
    }
}

fn optional_count(args: &Value, name: &str) -> Result<Option<usize>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|number| usize::try_from(number).ok())
            .filter(|number| *number > 0)
            .map(Some)
            .ok_or_else(|| format!("`{name}` must be a positive integer")),
    }
}

fn active_tab_id(app: &App) -> Option<u64> {
    let selected = app.tab_view.selected_page()?;
    let selected = selected.as_ptr();
    app.agent_tabs
        .borrow()
        .iter()
        .find(|tab| tab.page.as_ptr() == selected)
        .map(|tab| tab.id)
}

fn tab_ids(app: &App) -> Vec<u64> {
    app.agent_tabs.borrow().iter().map(|tab| tab.id).collect()
}

fn resolve_tab(app: &App, args: &Value) -> Result<AgentTab, String> {
    let requested = optional_id(args)?;
    let ids = tab_ids(app);
    let active = active_tab_id(app);
    let id = resolve_tab_id(&ids, active, requested)?;
    app.agent_tabs
        .borrow()
        .iter()
        .find(|tab| tab.id == id)
        .cloned()
        .ok_or_else(|| format!("no terminal with id {id}"))
}

fn tab_snapshot(app: &App, tab: &AgentTab, active_id: Option<u64>) -> Value {
    let pid = app
        .terminal_pids
        .borrow()
        .get(&(tab.terminal.as_ptr() as usize))
        .copied();
    let cwd = terminal_directory(&tab.terminal, pid);
    let index = app.tab_view.page_position(&tab.page);
    json!({
        "id": tab.id,
        "index": index.max(0),
        "title": tab.page.title().to_string(),
        "cwd": cwd,
        "active": active_id == Some(tab.id),
    })
}

fn tool_list_terminals(app: &Rc<App>) -> Result<Value, String> {
    let tabs: Vec<AgentTab> = app.agent_tabs.borrow().iter().cloned().collect();
    let active = active_tab_id(app);
    let mut entries = tabs
        .iter()
        .filter_map(|tab| {
            let index = app.tab_view.page_position(&tab.page);
            (index >= 0).then(|| (index, tab_snapshot(app, tab, active)))
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|(index, _)| *index);
    let list = entries
        .into_iter()
        .map(|(_, snapshot)| snapshot)
        .collect::<Vec<_>>();
    Ok(json!({
        "tabs": list,
        "tab_count": app.tab_view.n_pages(),
        "active_terminal_id": active,
    }))
}

fn tool_get_cwd(app: &Rc<App>, args: &Value) -> Result<Value, String> {
    let tab = resolve_tab(app, args)?;
    let pid = app
        .terminal_pids
        .borrow()
        .get(&(tab.terminal.as_ptr() as usize))
        .copied();
    let cwd = terminal_directory(&tab.terminal, pid).ok_or_else(|| {
        format!(
            "could not determine the working directory for terminal {}",
            tab.id
        )
    })?;
    let active = active_tab_id(app);
    Ok(json!({
        "terminal": tab_snapshot(app, &tab, active),
        "cwd": cwd,
    }))
}

fn tool_read_terminal(app: &Rc<App>, args: &Value) -> Result<Value, String> {
    let tab = resolve_tab(app, args)?;
    let max_lines = optional_count(args, "max_lines")?;
    let start_line = optional_count(args, "start_line")?;
    let end_line = optional_count(args, "end_line")?;
    let text = scrollback_text(&tab.terminal);
    let window = line_window(&text, max_lines, start_line, end_line)?;
    let active = active_tab_id(app);
    Ok(json!({
        "terminal": tab_snapshot(app, &tab, active),
        "text": window.text,
        "total_lines": window.total_lines,
        "start_line": window.start_line,
        "end_line": window.end_line,
        "returned_lines": window.returned_lines,
        "truncated": window.truncated_by_lines || window.truncated_by_bytes,
        "truncated_by_lines": window.truncated_by_lines,
        "truncated_by_bytes": window.truncated_by_bytes,
        "max_bytes": MAX_RESULT_BYTES,
    }))
}

fn scrollback_row_range(
    cursor_row: std::os::raw::c_long,
    scrollback: std::os::raw::c_long,
    row_count: std::os::raw::c_long,
) -> (std::os::raw::c_long, std::os::raw::c_long) {
    let row_count = row_count.max(1);
    let scrollback = if scrollback < 0 {
        cursor_row.max(0)
    } else {
        scrollback
    };
    let start_row = (cursor_row - scrollback - row_count).max(0);
    let end_row = cursor_row.saturating_add(row_count);
    (start_row, end_row)
}

fn scrollback_text(terminal: &vte::Terminal) -> String {
    let (start_row, end_row) = scrollback_row_range(
        terminal.cursor_position().1,
        terminal.scrollback_lines(),
        terminal.row_count(),
    );
    terminal
        .text_range_format(vte::Format::Text, start_row, 0, end_row, 0)
        .0
        .map(|text| text.to_string())
        .unwrap_or_default()
}

fn tool_get_selection(app: &Rc<App>, args: &Value) -> Result<Value, String> {
    let tab = resolve_tab(app, args)?;
    let selected = if tab.terminal.has_selection() {
        tab.terminal
            .text_selected(vte::Format::Text)
            .map(|text| text.to_string())
    } else {
        None
    };
    let (text, truncated) = match selected {
        Some(text) => {
            let (text, truncated) = clip_head_utf8(&text, MAX_RESULT_BYTES);
            (Some(text.to_string()), truncated)
        }
        None => (None, false),
    };
    let active = active_tab_id(app);
    Ok(json!({
        "terminal": tab_snapshot(app, &tab, active),
        "has_selection": text.is_some(),
        "text": text,
        "truncated": truncated,
        "max_bytes": MAX_RESULT_BYTES,
    }))
}

fn tool_send_input(app: &Rc<App>, args: &Value) -> Result<Value, String> {
    let tab = resolve_tab(app, args)?;
    let text = args
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| "`text` is required and must be a string".to_string())?;
    let submit = match args.get("submit") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(submit)) => *submit,
        Some(_) => return Err("`submit` must be a boolean".into()),
    };
    let payload = send_input_payload(text, submit);
    tab.terminal.feed_child(&payload);
    let active = active_tab_id(app);
    Ok(json!({
        "sent": true,
        "terminal": tab_snapshot(app, &tab, active),
        "text_bytes": text.len(),
        "bytes_sent": payload.len(),
        "submitted": submit,
    }))
}

fn tool_activate_terminal(app: &Rc<App>, args: &Value) -> Result<Value, String> {
    let tab = resolve_tab(app, args)?;
    app.tab_view.set_selected_page(&tab.page);
    app.window.present();
    tab.terminal.grab_focus();
    let active = active_tab_id(app);
    Ok(json!({ "terminal": tab_snapshot(app, &tab, active) }))
}

fn tool_new_terminal(app: &Rc<App>, args: &Value) -> Result<Value, String> {
    let cwd = match args.get("cwd") {
        None | Some(Value::Null) => None,
        Some(Value::String(cwd)) => Some(cwd.as_str()),
        Some(_) => return Err("`cwd` must be a string".into()),
    };
    if let Some(cwd) = cwd
        && (cwd.is_empty() || !Path::new(cwd).is_dir())
    {
        return Err(format!("`{cwd}` is not a directory"));
    }
    let id = app.new_tab(None, cwd);
    let tab = app
        .agent_tabs
        .borrow()
        .iter()
        .find(|tab| tab.id == id)
        .cloned()
        .ok_or_else(|| format!("could not register terminal {id}"))?;
    let active = active_tab_id(app);
    Ok(json!({ "terminal": tab_snapshot(app, &tab, active) }))
}

#[derive(Debug, PartialEq, Eq)]
struct LineWindow {
    text: String,
    total_lines: usize,
    start_line: usize,
    end_line: usize,
    returned_lines: usize,
    truncated_by_lines: bool,
    truncated_by_bytes: bool,
}

fn line_window(
    text: &str,
    max_lines: Option<usize>,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> Result<LineWindow, String> {
    if max_lines.is_some() && (start_line.is_some() || end_line.is_some()) {
        return Err("provide either `max_lines` or `start_line`/`end_line`, not both".into());
    }
    if let Some(max_lines) = max_lines
        && (max_lines == 0 || max_lines > MAX_READ_MAX_LINES)
    {
        return Err(format!(
            "`max_lines` must be between 1 and {MAX_READ_MAX_LINES}"
        ));
    }

    // VTE keeps empty rows below the cursor and the range used to capture
    // scrollback can include neighbouring empty rows. They are not content,
    // and including them would make a tail such as `max_lines: 5` return
    // blank rows.
    let mut lines = text.lines().collect::<Vec<_>>();
    while lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    let total_lines = lines.len();
    let (start, end, truncated_by_lines) = if start_line.is_some() || end_line.is_some() {
        if total_lines == 0 {
            return Err("the terminal scrollback is empty".into());
        }
        let start = start_line.unwrap_or(1);
        let end = end_line.unwrap_or(total_lines);
        if start == 0 || end == 0 {
            return Err("`start_line` and `end_line` are 1-based positive integers".into());
        }
        if start > end {
            return Err(format!(
                "`start_line` ({start}) must be less than or equal to `end_line` ({end})"
            ));
        }
        if end > total_lines {
            return Err(format!(
                "line range {start}..{end} is outside the terminal scrollback ({total_lines} lines)"
            ));
        }
        (start, end, false)
    } else {
        let max_lines = max_lines.unwrap_or(DEFAULT_READ_MAX_LINES);
        if total_lines == 0 {
            (0, 0, false)
        } else {
            let start = total_lines.saturating_sub(max_lines) + 1;
            (start, total_lines, total_lines > max_lines)
        }
    };

    let selected = if total_lines == 0 {
        String::new()
    } else {
        lines[start - 1..end].join("\n")
    };
    let (text, truncated_by_bytes) = clip_tail_utf8(&selected, MAX_RESULT_BYTES);
    let returned_lines = if total_lines == 0 { 0 } else { end - start + 1 };
    Ok(LineWindow {
        text: text.to_string(),
        total_lines,
        start_line: start,
        end_line: end,
        returned_lines,
        truncated_by_lines,
        truncated_by_bytes,
    })
}

fn clip_tail_utf8(text: &str, max_bytes: usize) -> (&str, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut start = text.len() - max_bytes;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    (&text[start..], true)
}

fn clip_head_utf8(text: &str, max_bytes: usize) -> (&str, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

fn send_input_payload(text: &str, submit: bool) -> Vec<u8> {
    let mut payload = Vec::with_capacity(text.len() + usize::from(submit));
    payload.extend_from_slice(text.as_bytes());
    if submit {
        payload.push(b'\r');
    }
    payload
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_terminals",
            "description": "List the terminals (tabs) open in the target Capella window. `id` is stable for the lifetime of the process; `index` is the current 0-based tab position. Includes the visible tab title, working directory (null when unknown), active state, and total tab count.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "get_cwd",
            "description": "Return the current working directory of a terminal. Defaults to the active terminal; pass `id` to inspect another tab. Returns an error when the directory cannot be determined.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 1 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "read_terminal",
            "description": "Read the terminal's scrollback using VTE's text API. By default returns the last 200 lines. Pass `max_lines` (1-2000) for a larger tail, or `start_line`/`end_line` for a 1-based inclusive line range of the full scrollback; do not combine those two forms. Empty rows at the edges of the captured buffer are omitted. Output is capped at 64 KiB and the result reports whether it was truncated.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 1 },
                    "max_lines": { "type": "integer", "minimum": 1, "maximum": MAX_READ_MAX_LINES },
                    "start_line": { "type": "integer", "minimum": 1 },
                    "end_line": { "type": "integer", "minimum": 1 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_selection",
            "description": "Return the text currently selected in a terminal, if any. Defaults to the active terminal. Does not change the selection.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 1 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "send_input",
            "description": "Feed literal text to a terminal's PTY through VTE. No shell wrapper is added and the text is not inspected or altered. With `submit` true (or when `text` itself contains newlines) the shell or running program can execute commands; use this deliberately. `submit` defaults to false and appends a carriage return (the Enter key).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 1 },
                    "text": { "type": "string" },
                    "submit": { "type": "boolean" }
                },
                "required": ["text"],
                "additionalProperties": false
            }
        },
        {
            "name": "activate_terminal",
            "description": "Focus a terminal tab and raise its Capella window. Defaults to the active terminal; pass `id` for another tab in the same window.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 1 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "new_terminal",
            "description": "Open a new shell tab in the target Capella window, optionally starting in an existing directory with `cwd`. Only normal shell tabs are created; there is no command parameter and no dialog is shown.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cwd": { "type": "string" }
                },
                "additionalProperties": false
            }
        }
    ])
}

fn tool_name_exists(name: &str) -> bool {
    tool_definitions().as_array().is_some_and(|tools| {
        tools
            .iter()
            .any(|tool| tool.get("name").and_then(Value::as_str) == Some(name))
    })
}

pub fn run_mcp() -> gtk::glib::ExitCode {
    let stdin = std::io::stdin();
    let mut input = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                eprintln!("capella mcp: could not read stdin: {error}");
                return gtk::glib::ExitCode::FAILURE;
            }
        }
        if line.trim().is_empty() {
            continue;
        }
        let Some(response) = handle_mcp_line(&line) else {
            continue;
        };
        if writeln!(output, "{response}").is_err() || output.flush().is_err() {
            break;
        }
    }
    gtk::glib::ExitCode::SUCCESS
}

fn handle_mcp_line(line: &str) -> Option<String> {
    let request: Value = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(error) => {
            return Some(rpc_error(
                Value::Null,
                -32700,
                format!("parse error: {error}"),
            ));
        }
    };
    let id = request.get("id").cloned()?;
    let method = request.get("method").and_then(Value::as_str);
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        Some("initialize") => {
            let protocol_version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-06-18")
                .to_string();
            Ok(json!({
                "protocolVersion": protocol_version,
                "capabilities": {
                    "tools": { "listChanged": false }
                },
                "serverInfo": {
                    "name": APP_NAME,
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": "Controls the live Capella terminal windows. Open Capella first; this bridge never launches it. Tools list terminals, read scrollback, working directories, and selections, send terminal input, focus tabs, and open shell tabs. send_input can execute commands when submit is true or the text contains newlines; use it deliberately."
            }))
        }
        Some("ping") => Ok(json!({})),
        Some("server/discover") => Err((-32601, "Method not found".into())),
        Some("tools/list") => Ok(json!({ "tools": tool_definitions() })),
        Some("tools/call") => mcp_call_tool(&params),
        Some(other) => Err((-32601, format!("unknown method `{other}`"))),
        None => Err((-32600, "missing method".into())),
    };
    Some(match result {
        Ok(result) => rpc_result(id, result),
        Err((code, message)) => rpc_error(id, code, message),
    })
}

fn mcp_call_tool(params: &Value) -> Result<Value, (i64, String)> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err((-32602, "tools/call requires a tool name".into()));
    };
    if !tool_name_exists(name) {
        return Err((-32602, format!("Unknown tool: {name}")));
    }
    let arguments = params
        .get("arguments")
        .filter(|arguments| !arguments.is_null())
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return Err((-32602, "tool arguments must be a JSON object".into()));
    }
    match app_call(
        "agent.call",
        json!({ "name": name, "arguments": arguments }),
    ) {
        Ok(result) => Ok(result),
        Err(error) => Ok(tool_error(error)),
    }
}

enum SocketCallError {
    Connect(String),
    Fatal(String),
}

fn call_socket(path: &Path, method: &str, params: &Value) -> Result<Value, SocketCallError> {
    let stream = UnixStream::connect(path).map_err(|error| {
        SocketCallError::Connect(format!(
            "could not connect to the Capella agent socket {}: {error}",
            path.display()
        ))
    })?;
    stream
        .set_read_timeout(Some(SOCKET_TIMEOUT))
        .map_err(|error| {
            SocketCallError::Fatal(format!("could not configure agent socket: {error}"))
        })?;
    stream
        .set_write_timeout(Some(SOCKET_TIMEOUT))
        .map_err(|error| {
            SocketCallError::Fatal(format!("could not configure agent socket: {error}"))
        })?;
    let mut reader = BufReader::new(stream.try_clone().map_err(|error| {
        SocketCallError::Fatal(format!("could not clone agent socket: {error}"))
    })?);
    let mut writer = stream;
    let request = json!({
        "jsonrpc": JSON_RPC_VERSION,
        "id": 1,
        "method": method,
        "params": params,
    });
    writeln!(writer, "{request}")
        .map_err(|error| SocketCallError::Fatal(format!("could not write to Capella: {error}")))?;
    writer.flush().map_err(|error| {
        SocketCallError::Fatal(format!("could not flush Capella request: {error}"))
    })?;
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).map_err(|error| {
            SocketCallError::Fatal(format!("could not read from Capella: {error}"))
        })?;
        if read == 0 {
            return Err(SocketCallError::Fatal(format!(
                "Capella closed the agent connection at {}",
                path.display()
            )));
        }
        let response: Value = serde_json::from_str(line.trim()).map_err(|error| {
            SocketCallError::Fatal(format!("invalid response from Capella: {error}"))
        })?;
        if let Some(error) = response.get("error") {
            return Err(SocketCallError::Fatal(
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Capella rejected the request")
                    .to_string(),
            ));
        }
        if response.get("id").and_then(Value::as_i64) == Some(1) {
            return response
                .get("result")
                .cloned()
                .ok_or_else(|| SocketCallError::Fatal("Capella response had no result".into()));
        }
    }
}

fn app_call(method: &str, params: Value) -> Result<Value, String> {
    let deadline = Instant::now() + CONNECT_RETRY_TIMEOUT;
    loop {
        let attempt = match resolve_socket_path() {
            Ok(path) => call_socket(&path, method, &params),
            Err(error) => Err(SocketCallError::Connect(error)),
        };
        match attempt {
            Ok(result) => return Ok(result),
            Err(SocketCallError::Fatal(error)) => return Err(error),
            Err(SocketCallError::Connect(error)) => {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "{error} (waited {}s for a Capella window)",
                        CONNECT_RETRY_TIMEOUT.as_secs()
                    ));
                }
                thread::sleep(CONNECT_RETRY_INTERVAL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempRuntime(PathBuf);

    impl TempRuntime {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "capella-agent-test-{}-{}",
                std::process::id(),
                TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempRuntime {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn tab_ids_are_monotonic_and_resolution_defaults_to_active() {
        assert_eq!(next_tab_id(0), 1);
        assert_eq!(next_tab_id(1), 2);
        assert_eq!(next_tab_id(41), 42);
        assert_eq!(resolve_tab_id(&[1, 2, 3], Some(2), None).unwrap(), 2);
        assert_eq!(resolve_tab_id(&[1, 2, 3], Some(2), Some(3)).unwrap(), 3);
        assert!(resolve_tab_id(&[1, 2, 3], Some(2), Some(9)).is_err());
        assert!(resolve_tab_id(&[1, 2, 3], None, None).is_err());
    }

    #[test]
    fn input_payload_is_literal_and_submit_appends_a_carriage_return() {
        assert_eq!(send_input_payload("ls -la", false), b"ls -la");
        assert_eq!(send_input_payload("ls -la", true), b"ls -la\r");
        assert_eq!(send_input_payload("", true), b"\r");
        assert_eq!(send_input_payload("echo 'a b'\n", false), b"echo 'a b'\n");
    }

    #[test]
    fn read_window_defaults_to_the_tail_and_reports_truncation() {
        let text = "one\ntwo\nthree\nfour\nfive\n";
        let window = line_window(text, Some(2), None, None).unwrap();
        assert_eq!(window.text, "four\nfive");
        assert_eq!(window.start_line, 4);
        assert_eq!(window.end_line, 5);
        assert_eq!(window.returned_lines, 2);
        assert_eq!(window.total_lines, 5);
        assert!(window.truncated_by_lines);
        assert!(!window.truncated_by_bytes);
    }

    #[test]
    fn read_window_accepts_inclusive_ranges_and_rejects_bad_bounds() {
        let text = "one\ntwo\nthree\nfour\nfive";
        let window = line_window(text, None, Some(2), Some(4)).unwrap();
        assert_eq!(window.text, "two\nthree\nfour");
        assert_eq!((window.start_line, window.end_line), (2, 4));
        assert!(!window.truncated_by_lines);
        assert!(line_window(text, None, Some(0), None).is_err());
        assert!(line_window(text, None, None, Some(6)).is_err());
        assert!(line_window(text, None, Some(4), Some(2)).is_err());
        assert!(line_window(text, Some(10), Some(2), None).is_err());
        assert!(line_window(text, Some(0), None, None).is_err());
        assert!(line_window(text, Some(MAX_READ_MAX_LINES + 1), None, None).is_err());
    }

    #[test]
    fn empty_scrollback_is_readable_but_has_no_range() {
        let window = line_window("", None, None, None).unwrap();
        assert_eq!(window.text, "");
        assert_eq!(window.total_lines, 0);
        assert_eq!(window.returned_lines, 0);
        assert!(!window.truncated_by_lines);
        assert!(line_window("", None, Some(1), Some(1)).is_err());
    }

    #[test]
    fn empty_rows_below_the_cursor_are_trimmed_before_limiting() {
        let text = "prompt$ echo hi\nhi\n\n\n\n";
        let window = line_window(text, Some(2), None, None).unwrap();
        assert_eq!(window.text, "prompt$ echo hi\nhi");
        assert_eq!(window.total_lines, 2);
        assert!(!window.truncated_by_lines);
        let window = line_window(text, None, Some(2), Some(2)).unwrap();
        assert_eq!(window.text, "hi");
        assert!(line_window(text, None, None, Some(4)).is_err());
    }

    #[test]
    fn empty_rows_at_the_capture_edges_are_trimmed() {
        let text = "\n\nprompt$ echo hi\nhi\n\n\n";
        let window = line_window(text, Some(2), None, None).unwrap();
        assert_eq!(window.text, "prompt$ echo hi\nhi");
        assert_eq!(window.returned_lines, 2);
        let window = line_window(text, None, Some(1), Some(1)).unwrap();
        assert_eq!(window.text, "prompt$ echo hi");
    }

    #[test]
    fn scrollback_rows_cover_history_and_the_visible_screen() {
        assert_eq!(scrollback_row_range(0, 10_000, 26), (0, 26));
        assert_eq!(scrollback_row_range(60, 10_000, 26), (0, 86));
        assert_eq!(scrollback_row_range(100_000, 10_000, 26), (89_974, 100_026));
        assert_eq!(scrollback_row_range(100, -1, 26), (0, 126));
        assert_eq!(scrollback_row_range(10, 0, 0), (9, 11));
    }

    #[test]
    fn utf8_clipping_keeps_both_halves_valid() {
        let text = "héllo";
        assert_eq!(clip_tail_utf8(text, 4), ("llo", true));
        assert_eq!(clip_tail_utf8(text, 6), (text, false));
        assert_eq!(clip_head_utf8(text, 2), ("h", true));
        assert_eq!(clip_head_utf8(text, 4), ("hél", true));
        assert_eq!(clip_head_utf8(text, 6), (text, false));
        assert_eq!(clip_tail_utf8("", 0), ("", false));
    }

    #[test]
    fn instance_socket_and_active_paths_are_named_per_pid() {
        let runtime = Path::new("/run/user/1000");
        assert_eq!(instance_socket_name(4321), "sirius-capella-4321.sock");
        assert_eq!(
            instance_socket_path_in(runtime, 4321),
            runtime.join("sirius-capella-4321.sock")
        );
        assert_eq!(
            active_file_path_in(runtime),
            runtime.join("sirius-capella.active")
        );
        assert_eq!(parse_pid("4321\n"), Some(4321));
        assert_eq!(parse_pid("0"), None);
        assert_eq!(parse_pid("not-a-pid"), None);
    }

    #[test]
    fn active_file_is_preferred_then_a_single_instance_socket() {
        let runtime = TempRuntime::new();
        let first = runtime.path().join("sirius-capella-111.sock");
        let second = runtime.path().join("sirius-capella-222.sock");
        fs::write(&first, "").unwrap();
        fs::write(&second, "").unwrap();
        let error = resolve_socket_path_in(runtime.path(), None).unwrap_err();
        assert!(error.contains("Multiple Capella windows"), "{error}");
        write_active_pid_in(runtime.path(), 222).unwrap();
        assert_eq!(
            resolve_socket_path_in(runtime.path(), None).unwrap(),
            second
        );
        fs::remove_file(&second).unwrap();
        assert_eq!(resolve_socket_path_in(runtime.path(), None).unwrap(), first);
        fs::remove_file(&first).unwrap();
        assert!(
            resolve_socket_path_in(runtime.path(), None)
                .unwrap_err()
                .contains("Capella is not running")
        );
    }

    #[test]
    fn socket_override_wins_and_stale_active_pid_is_ignored() {
        let runtime = TempRuntime::new();
        let override_path = runtime.path().join("custom.sock");
        assert_eq!(
            resolve_socket_path_in(runtime.path(), Some(&override_path)).unwrap(),
            override_path
        );
        write_active_pid_in(runtime.path(), 999).unwrap();
        assert!(resolve_socket_path_in(runtime.path(), None).is_err());
        fs::write(runtime.path().join("sirius-capella-123.sock"), "").unwrap();
        assert_eq!(
            resolve_socket_path_in(runtime.path(), None).unwrap(),
            runtime.path().join("sirius-capella-123.sock")
        );
        fs::write(runtime.path().join("sirius-capella-x.sock"), "").unwrap();
        fs::write(runtime.path().join("other.sock"), "").unwrap();
        assert_eq!(
            instance_sockets_in(runtime.path()),
            vec![runtime.path().join("sirius-capella-123.sock")]
        );
    }

    #[test]
    fn active_file_is_cleared_only_for_the_matching_pid() {
        let runtime = TempRuntime::new();
        write_active_pid_in(runtime.path(), 111).unwrap();
        assert_eq!(read_active_pid_in(runtime.path()), Some(111));
        assert!(!clear_active_if_pid_in(runtime.path(), 222));
        assert_eq!(read_active_pid_in(runtime.path()), Some(111));
        assert!(clear_active_if_pid_in(runtime.path(), 111));
        assert!(read_active_pid_in(runtime.path()).is_none());
        assert!(fs::metadata(active_file_path_in(runtime.path())).is_err());
    }

    #[test]
    fn mcp_initialize_echoes_the_requested_protocol_version() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }
        })
        .to_string();
        let response: Value = serde_json::from_str(&handle_mcp_line(&request).unwrap()).unwrap();
        assert_eq!(response["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(
            response["result"]["capabilities"]["tools"]["listChanged"],
            false
        );
        assert_eq!(response["result"]["serverInfo"]["name"], "capella");
    }

    #[test]
    fn mcp_discover_probe_is_promptly_rejected() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": "server-discover-probe-1",
            "method": "server/discover",
            "params": {}
        })
        .to_string();
        let response: Value = serde_json::from_str(&handle_mcp_line(&request).unwrap()).unwrap();
        assert_eq!(response["error"]["code"], -32601);
        assert_eq!(response["id"], "server-discover-probe-1");
        assert!(response.get("result").is_none());
    }

    #[test]
    fn mcp_tools_list_works_without_a_capella_window() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {}
        })
        .to_string();
        let response: Value = serde_json::from_str(&handle_mcp_line(&request).unwrap()).unwrap();
        let tools = response["result"]["tools"].as_array().unwrap();
        let names = tools
            .iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str))
            .collect::<Vec<_>>();
        for expected in [
            "list_terminals",
            "get_cwd",
            "read_terminal",
            "get_selection",
            "send_input",
            "activate_terminal",
            "new_terminal",
        ] {
            assert!(names.contains(&expected), "missing tool {expected}");
        }
        assert!(tools.iter().all(|tool| tool.get("outputSchema").is_none()));
        assert!(
            tools
                .iter()
                .all(|tool| tool["inputSchema"]["type"] == "object")
        );
    }

    #[test]
    fn mcp_unknown_tool_is_a_json_rpc_error() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "missing", "arguments": {} }
        })
        .to_string();
        let response: Value = serde_json::from_str(&handle_mcp_line(&request).unwrap()).unwrap();
        assert_eq!(response["error"]["code"], -32602);
        assert_eq!(response["error"]["message"], "Unknown tool: missing");
    }

    #[test]
    fn notifications_are_ignored_and_ping_is_answered() {
        let notification = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        })
        .to_string();
        assert!(handle_mcp_line(&notification).is_none());
        let ping = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "ping",
            "params": {}
        })
        .to_string();
        let response: Value = serde_json::from_str(&handle_mcp_line(&ping).unwrap()).unwrap();
        assert_eq!(response["result"], json!({}));
        assert_eq!(response["id"], 3);
    }

    #[test]
    fn direct_protocol_describes_the_same_tools() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "agent.describe",
            "params": {}
        })
        .to_string();
        let response: Value = serde_json::from_str(&handle_line(&request).unwrap()).unwrap();
        let tools = response["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|tool| tool["name"] == "read_terminal"));
        assert_eq!(response["result"]["server"]["name"], "capella");
    }
}
