use crate::protocol::{
    CodeFromDataResult, DebugPaused, DocumentCompleteResult, DocumentFormatResult,
    DocumentUpdateResult, DumpNode, HostEvent, HoverResult, InitializeResult, NuGetReadmeResult,
    NuGetSearchResult, NuGetVersionsResult, RunFinished,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone)]
enum PendingRequest {
    Initialize,
    DocumentUpdate { uri: String },
    DocumentComplete { uri: String, offset: usize },
    DocumentHover { uri: String, offset: usize },
    CompletionDescription { uri: String, label: String },
    DocumentFormat { uri: String },
    ScriptRun,
    ScriptCancel,
    DebugContinue,
    DebugStop,
    NuGetSearch,
    NuGetVersions,
    NuGetReadme,
    NuGetClearCache,
    CodeFromData,
    UtilInputResult,
    Shutdown,
}

pub struct HostClient {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    next_id: AtomicU64,
    pending: Arc<Mutex<HashMap<u64, PendingRequest>>>,
    events_rx: Receiver<HostEvent>,
}

impl HostClient {
    pub fn spawn() -> Result<Self, String> {
        let mut cmd = build_host_command()?;
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn RoslynRust.Core.Host: {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to open host stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to open host stdout".to_string())?;

        let stdin = Arc::new(Mutex::new(stdin));
        let pending: Arc<Mutex<HashMap<u64, PendingRequest>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = mpsc::channel::<HostEvent>();

        let reader_pending = Arc::clone(&pending);
        thread::spawn(move || reader_loop(stdout, reader_pending, tx));

        let client = Self {
            child,
            stdin,
            next_id: AtomicU64::new(1),
            pending,
            events_rx: rx,
        };
        client.initialize()?;
        Ok(client)
    }

    pub fn try_recv_event(&self) -> Option<HostEvent> {
        self.events_rx.try_recv().ok()
    }

    #[cfg(test)]
    pub fn recv_event_timeout(&self, timeout: std::time::Duration) -> Option<HostEvent> {
        self.events_rx.recv_timeout(timeout).ok()
    }

    pub fn initialize(&self) -> Result<u64, String> {
        self.send_request("initialize", json!({}), PendingRequest::Initialize)
    }

    pub fn update_document(
        &self,
        uri: &str,
        text: &str,
        imports: Option<&[String]>,
        base_dir: Option<&str>,
    ) -> Result<u64, String> {
        let mut params = json!({ "uri": uri, "text": text });
        if let Some(imp) = imports {
            params["imports"] = json!(imp);
        }
        if let Some(dir) = base_dir {
            params["baseDir"] = json!(dir);
        }
        self.send_request(
            "document/update",
            params,
            PendingRequest::DocumentUpdate {
                uri: uri.to_string(),
            },
        )
    }

    pub fn complete(&self, uri: &str, offset: usize) -> Result<u64, String> {
        self.send_request(
            "document/complete",
            json!({ "uri": uri, "offset": offset }),
            PendingRequest::DocumentComplete {
                uri: uri.to_string(),
                offset,
            },
        )
    }

    pub fn hover(&self, uri: &str, offset: usize) -> Result<u64, String> {
        self.send_request(
            "document/hover",
            json!({ "uri": uri, "offset": offset }),
            PendingRequest::DocumentHover {
                uri: uri.to_string(),
                offset,
            },
        )
    }

    pub fn completion_description(&self, uri: &str, offset: usize, label: &str) -> Result<u64, String> {
        self.send_request(
            "completion/description",
            json!({ "uri": uri, "offset": offset, "label": label }),
            PendingRequest::CompletionDescription {
                uri: uri.to_string(),
                label: label.to_string(),
            },
        )
    }

    pub fn format_document(&self, uri: &str) -> Result<u64, String> {
        self.send_request(
            "document/format",
            json!({ "uri": uri }),
            PendingRequest::DocumentFormat {
                uri: uri.to_string(),
            },
        )
    }

    pub fn run_script(
        &self,
        code: &str,
        stdin: &str,
        imports: Option<&[String]>,
        base_dir: Option<&str>,
        breakpoints: &[usize],
    ) -> Result<u64, String> {
        let mut params = json!({
            "code": code,
            "stdin": stdin,
            "debug": !breakpoints.is_empty(),
            "breakpoints": breakpoints,
        });
        if let Some(imp) = imports {
            params["imports"] = json!(imp);
        }
        if let Some(dir) = base_dir {
            params["baseDir"] = json!(dir);
        }
        self.send_request("script/run", params, PendingRequest::ScriptRun)
    }

    pub fn cancel_script(&self) -> Result<u64, String> {
        self.send_request("script/cancel", json!({}), PendingRequest::ScriptCancel)
    }

    pub fn debug_continue(&self) -> Result<u64, String> {
        self.send_request("debug/continue", json!({}), PendingRequest::DebugContinue)
    }

    pub fn debug_stop(&self) -> Result<u64, String> {
        self.send_request("debug/stop", json!({}), PendingRequest::DebugStop)
    }

    pub fn nuget_search(&self, query: &str, take: usize) -> Result<u64, String> {
        self.send_request(
            "nuget/search",
            json!({ "query": query, "take": take }),
            PendingRequest::NuGetSearch,
        )
    }

    pub fn nuget_versions(&self, package_id: &str) -> Result<u64, String> {
        self.send_request(
            "nuget/versions",
            json!({ "packageId": package_id }),
            PendingRequest::NuGetVersions,
        )
    }

    pub fn nuget_readme(&self, package_id: &str, version: &str) -> Result<u64, String> {
        self.send_request(
            "nuget/readme",
            json!({ "packageId": package_id, "version": version }),
            PendingRequest::NuGetReadme,
        )
    }

    pub fn nuget_clear_cache(&self) -> Result<u64, String> {
        self.send_request("nuget/clearCache", json!({}), PendingRequest::NuGetClearCache)
    }

    pub fn code_from_data(&self, format: &str, data: &str) -> Result<u64, String> {
        self.send_request(
            "util/codeFromData",
            json!({ "format": format, "data": data }),
            PendingRequest::CodeFromData,
        )
    }

    /// Answer a Util.Input / MessageBox dialog. The value is sent back to the script.
    pub fn util_input_result(
        &self,
        id: i64,
        ok: bool,
        button: &str,
        val: Value,
    ) -> Result<u64, String> {
        let mut params = serde_json::Map::new();
        params.insert("id".into(), json!(id));
        params.insert("ok".into(), json!(ok));
        params.insert("button".into(), json!(button));
        params.insert("value".into(), val);
        self.send_request(
            "util/inputResult",
            Value::Object(params),
            PendingRequest::UtilInputResult,
        )
    }

    pub fn shutdown(&mut self) {
        let _ = self.send_request("shutdown", json!({}), PendingRequest::Shutdown);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn send_request(
        &self,
        method: &str,
        params: Value,
        tag: PendingRequest,
    ) -> Result<u64, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        {
            let mut map = self.pending.lock().map_err(|_| "pending lock poisoned")?;
            map.insert(id, tag);
        }
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        let mut stdin = self.stdin.lock().map_err(|_| "stdin lock poisoned")?;
        writeln!(stdin, "{line}").map_err(|e| format!("Host stdin write failed: {e}"))?;
        stdin
            .flush()
            .map_err(|e| format!("Host stdin flush failed: {e}"))?;
        Ok(id)
    }
}

impl Drop for HostClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn reader_loop(
    stdout: std::process::ChildStdout,
    pending: Arc<Mutex<HashMap<u64, PendingRequest>>>,
    tx: Sender<HostEvent>,
) {
    let reader = BufReader::new(stdout);
    for line_res in reader.lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(e) => {
                let _ = tx.send(HostEvent::HostExited(format!("stdout read error: {e}")));
                return;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let _ = tx.send(HostEvent::HostError(format!(
                    "Invalid JSON from host: {e}"
                )));
                continue;
            }
        };

        if let Some(method) = msg.get("method").and_then(|v| v.as_str()) {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            handle_notification(method, params, &tx);
            continue;
        }

        if let Some(id) = msg.get("id").and_then(|v| v.as_u64()) {
            let tag = pending.lock().ok().and_then(|mut m| m.remove(&id));
            if let Some(err) = msg.get("error") {
                let err_msg = err
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown RPC error");
                let _ = tx.send(HostEvent::HostError(err_msg.to_string()));
                continue;
            }
            let result = msg.get("result").cloned().unwrap_or(Value::Null);
            if let Some(req) = tag {
                handle_response(req, result, &tx);
            }
        }
    }
    let _ = tx.send(HostEvent::HostExited("Host process closed stdout".into()));
}

fn handle_notification(method: &str, params: Value, tx: &Sender<HostEvent>) {
    match method {
        "run/status" => {
            if let Some(msg) = params.get("message").and_then(|v| v.as_str()) {
                let _ = tx.send(HostEvent::RunStatus(msg.to_string()));
            }
        }
        "output/text" => {
            if let Some(text) = params.get("text").and_then(|v| v.as_str()) {
                let _ = tx.send(HostEvent::OutputText(text.to_string()));
            }
        }
        "output/dump" => {
            if let Some(node_val) = params.get("node") {
                if let Ok(node) = serde_json::from_value::<DumpNode>(node_val.clone()) {
                    let marker_id = params
                        .get("markerId")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let _ = tx.send(HostEvent::OutputDump { node, marker_id });
                }
            }
        }
        "output/replace" => {
            if let (Some(marker_id), Some(node_val)) = (
                params.get("markerId").and_then(|v| v.as_str()),
                params.get("node"),
            ) {
                if let Ok(node) = serde_json::from_value::<DumpNode>(node_val.clone()) {
                    let _ = tx.send(HostEvent::OutputReplace {
                        marker_id: marker_id.to_string(),
                        node,
                    });
                }
            }
        }
        "debug/paused" => {
            if let Ok(paused) = serde_json::from_value::<DebugPaused>(params) {
                let _ = tx.send(HostEvent::DebugPaused(paused));
            }
        }
        "util/input" => {
            let _ = tx.send(HostEvent::UtilInput(crate::protocol::UtilInputRequest::from_json(&params)));
        }
        "run/finished" => {
            if let Ok(finished) = serde_json::from_value::<RunFinished>(params) {
                let _ = tx.send(HostEvent::RunFinished(finished));
            }
        }
        _ => {}
    }
}

fn handle_response(req: PendingRequest, result: Value, tx: &Sender<HostEvent>) {
    match req {
        PendingRequest::Initialize => {
            if let Ok(init) = serde_json::from_value::<InitializeResult>(result) {
                let _ = tx.send(HostEvent::Initialized(init));
            }
        }
        PendingRequest::DocumentUpdate { uri } => {
            if let Ok(res) = serde_json::from_value::<DocumentUpdateResult>(result) {
                let _ = tx.send(HostEvent::Diagnostics {
                    uri,
                    diagnostics: res.diagnostics,
                });
            }
        }
        PendingRequest::DocumentComplete { uri, offset } => {
            if let Ok(res) = serde_json::from_value::<DocumentCompleteResult>(result) {
                let _ = tx.send(HostEvent::Completions {
                    uri,
                    offset,
                    items: res.items,
                });
            }
        }
        PendingRequest::DocumentHover { uri, offset } => {
            if let Ok(res) = serde_json::from_value::<HoverResult>(result) {
                let _ = tx.send(HostEvent::Hover {
                    uri,
                    offset,
                    result: res,
                });
            }
        }
        PendingRequest::CompletionDescription { uri, label } => {
            let text = result.get("text").and_then(|v| v.as_str()).map(|s| s.to_string());
            let _ = tx.send(HostEvent::CompletionDescription { uri, label, text });
        }
        PendingRequest::DocumentFormat { uri } => {
            if let Ok(res) = serde_json::from_value::<DocumentFormatResult>(result) {
                let _ = tx.send(HostEvent::Formatted {
                    uri,
                    text: res.text,
                });
            }
        }
        PendingRequest::NuGetSearch => {
            if let Ok(res) = serde_json::from_value::<NuGetSearchResult>(result) {
                let _ = tx.send(HostEvent::NuGetSearchResults(res.items));
            }
        }
        PendingRequest::NuGetVersions => {
            if let Ok(res) = serde_json::from_value::<NuGetVersionsResult>(result) {
                let _ = tx.send(HostEvent::NuGetVersions {
                    package_id: res.package_id,
                    versions: res.versions,
                });
            }
        }
        PendingRequest::NuGetReadme => {
            if let Ok(res) = serde_json::from_value::<NuGetReadmeResult>(result) {
                let _ = tx.send(HostEvent::NuGetReadme(res.markdown));
            }
        }
        PendingRequest::NuGetClearCache => {
            let freed = result
                .get("freedBytes")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let _ = tx.send(HostEvent::NuGetCacheCleared { freed_bytes: freed });
        }
        PendingRequest::CodeFromData => {
            if let Ok(res) = serde_json::from_value::<CodeFromDataResult>(result) {
                let _ = tx.send(HostEvent::CodeFromData(res.code));
            }
        }
        PendingRequest::ScriptRun
        | PendingRequest::ScriptCancel
        | PendingRequest::DebugContinue
        | PendingRequest::DebugStop
        | PendingRequest::Shutdown
        | PendingRequest::UtilInputResult => {}
    }
}

/// Host executable file name: Windows adds the .exe suffix, Linux does not.
pub(crate) const HOST_EXE_NAME: &str = if cfg!(windows) {
    "RoslynRust.Core.Host.exe"
} else {
    "RoslynRust.Core.Host"
};

/// Finds the RoslynRust.Core.Host executable.
///
/// A bundled host shipped next to the IDE executable always wins, so a portable
/// package uses its own self-contained host (no .NET runtime or SDK required):
///   1. <exe dir>/host/RoslynRust.Core.Host(.exe)
///   2. <exe dir>/RoslynRust.Core.Host(.exe)
/// Only when neither exists do the development/build locations get searched.
pub fn find_host_executable() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let mut search_roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = &exe_dir {
        let mut cur = Some(dir.clone());
        for _ in 0..5 {
            if let Some(d) = cur {
                search_roots.push(d.clone());
                cur = d.parent().map(Path::to_path_buf);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        search_roots.push(cwd.clone());
        if let Some(p) = cwd.parent() {
            search_roots.push(p.to_path_buf());
        }
    }
    search_roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    if let Some(p) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() {
        search_roots.push(p.to_path_buf());
    }
    if let Some(p) = sibling_host_executable(exe_dir.as_deref()) {
        return Some(p);
    }
    // Single-file Release: extract the embedded self-contained host on first run.
    if let Some(p) = crate::embedded_host::embedded_host_executable() {
        return Some(p);
    }
    resolve_host_executable(None, &search_roots)
}

/// Host bundled right next to the IDE executable (portable folder or override).
pub(crate) fn sibling_host_executable(exe_dir: Option<&Path>) -> Option<PathBuf> {
    let dir = exe_dir?;
    for rel in [
        Path::new("host").join(HOST_EXE_NAME),
        PathBuf::from(HOST_EXE_NAME),
    ] {
        let candidate = dir.join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub(crate) fn resolve_host_executable(
    exe_dir: Option<&Path>,
    search_roots: &[PathBuf],
) -> Option<PathBuf> {
    let bundled = [
        Path::new("host").join(HOST_EXE_NAME),
        PathBuf::from(HOST_EXE_NAME),
    ];
    if let Some(dir) = exe_dir {
        for rel in &bundled {
            let candidate = dir.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut rel_candidates: Vec<PathBuf> = bundled.to_vec();
    for rel in [
        "RoslynRust.Core.Host/bin/Debug/net10.0",
        "RoslynRust.Core.Host/bin/Release/net10.0",
    ] {
        rel_candidates.push(Path::new(rel).join(HOST_EXE_NAME));
    }
    let rids: &[&str] = if cfg!(windows) {
        &["win-x64", "win-x86", "win-arm64"]
    } else {
        &["linux-x64", "linux-arm64"]
    };
    for rid in rids {
        for suffix in ["", "/publish"] {
            rel_candidates.push(
                Path::new("RoslynRust.Core.Host/bin/Release/net10.0")
                    .join(rid)
                    .join(suffix.trim_start_matches('/'))
                    .join(HOST_EXE_NAME),
            );
        }
    }

    for root in search_roots {
        for rel in &rel_candidates {
            let candidate = root.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn build_host_command() -> Result<Command, String> {
    if let Some(exe) = find_host_executable() {
        return Ok(Command::new(exe));
    }

    let manifest_parent = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."));
    let csproj = manifest_parent.join("RoslynRust.Core.Host/RoslynRust.Core.Host.csproj");
    if csproj.is_file() {
        let mut cmd = Command::new("dotnet");
        cmd.arg("run")
            .arg("--project")
            .arg(csproj)
            .arg("--no-build");
        return Ok(cmd);
    }

    Err(format!("Could not locate {HOST_EXE_NAME} or RoslynRust.Core.Host.csproj"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_host_next_to_ide_wins_over_dev_paths() {
        let base = std::env::temp_dir().join(format!("rd-host-resolve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let pkg = base.join("pkg");
        let dev = base.join("dev");
        std::fs::create_dir_all(pkg.join("host")).unwrap();
        std::fs::create_dir_all(dev.join("RoslynRust.Core.Host/bin/Release/net10.0")).unwrap();
        let dev_host = dev.join("RoslynRust.Core.Host/bin/Release/net10.0").join(HOST_EXE_NAME);
        std::fs::write(&dev_host, b"dev").unwrap();
        let roots = vec![pkg.clone(), dev.clone()];

        // No bundled host: falls back to the development build output.
        assert_eq!(resolve_host_executable(Some(&pkg), &roots), Some(dev_host.clone()));

        // Sibling exe next to the IDE beats the dev path.
        let sibling = pkg.join(HOST_EXE_NAME);
        std::fs::write(&sibling, b"sibling").unwrap();
        assert_eq!(resolve_host_executable(Some(&pkg), &roots), Some(sibling.clone()));

        // host subfolder beats both the sibling exe and the dev path.
        let bundled = pkg.join("host").join(HOST_EXE_NAME);
        std::fs::write(&bundled, b"bundled").unwrap();
        assert_eq!(resolve_host_executable(Some(&pkg), &roots), Some(bundled));

        let _ = std::fs::remove_dir_all(&base);
    }
    use std::time::Duration;

    #[test]
    fn live_integration_initialize_complete_and_dump_table() {
        let client = HostClient::spawn().expect("spawn RoslynRust.Core.Host");

        let mut initialized = false;
        for _ in 0..20 {
            if let Some(HostEvent::Initialized(init)) =
                client.recv_event_timeout(Duration::from_secs(10))
            {
                assert!(init.capabilities.structured_dump);
                assert!(init.capabilities.debugging);
                initialized = true;
                break;
            }
        }
        assert!(initialized, "Host did not return Initialized");

        let sample = "Console.";
        client
            .update_document("file:///test.csx", sample, None, None)
            .expect("update_document");
        client
            .complete("file:///test.csx", sample.len())
            .expect("complete");

        let mut got_completions = false;
        for _ in 0..20 {
            match client.recv_event_timeout(Duration::from_secs(10)) {
                Some(HostEvent::Completions { items, .. }) => {
                    assert!(items.iter().any(|i| i.label == "WriteLine"));
                    got_completions = true;
                    break;
                }
                Some(_) => continue,
                None => break,
            }
        }
        assert!(got_completions, "Did not receive completions");

        let code = r#"
Console.WriteLine("Rust GPUI integration OK");
new[] {
    new { Id = 1, Name = "Alice" },
    new { Id = 2, Name = "Bob" }
}.Dump("Users");
"#;
        client
            .run_script(code, "", None, None, &[])
            .expect("run_script");

        let mut saw_text = false;
        let mut saw_users_table = false;
        let mut finished_ok = false;

        for _ in 0..40 {
            match client.recv_event_timeout(Duration::from_secs(15)) {
                Some(HostEvent::OutputText(t)) => {
                    if t.contains("Rust GPUI integration OK") {
                        saw_text = true;
                    }
                }
                Some(HostEvent::OutputDump { node, .. }) => {
                    if node.kind == "table" && node.label.as_deref() == Some("Users") {
                        assert_eq!(node.columns.as_ref().unwrap(), &vec!["Id", "Name"]);
                        assert_eq!(node.rows.as_ref().unwrap().len(), 2);
                        saw_users_table = true;
                    }
                }
                Some(HostEvent::RunFinished(fin)) => {
                    assert!(fin.success, "Script failed: {:?}", fin.diagnostics);
                    finished_ok = true;
                    break;
                }
                Some(_) => continue,
                None => break,
            }
        }

        assert!(saw_text, "Did not receive output/text");
        assert!(saw_users_table, "Did not receive Users DumpNode table");
        assert!(finished_ok, "Did not receive run/finished");
    }

    #[test]
    fn live_integration_debugger_breakpoint_locals_and_continue() {
        let client = HostClient::spawn().expect("spawn RoslynRust.Core.Host");

        // Wait for Initialized
        for _ in 0..20 {
            if let Some(HostEvent::Initialized(_)) =
                client.recv_event_timeout(Duration::from_secs(10))
            {
                break;
            }
        }

        // Line 1: var x = 10;
        // Line 2: var name = "Mehran";
        // Line 3: Console.WriteLine($"{name}:{x}");  <-- breakpoint on line 3!
        let code = "var x = 10;\nvar name = \"Mehran\";\nConsole.WriteLine($\"{name}:{x}\");\n";
        client
            .run_script(code, "", None, None, &[3])
            .expect("run_script with breakpoint");

        let mut saw_paused = false;
        let mut finished_ok = false;

        for _ in 0..40 {
            match client.recv_event_timeout(Duration::from_secs(15)) {
                Some(HostEvent::DebugPaused(paused)) => {
                    assert_eq!(paused.line, 3);
                    assert!(
                        paused.locals.iter().any(|f| f.name == "x"),
                        "Expected local 'x' in paused locals: {:?}",
                        paused.locals
                    );
                    assert!(
                        paused.locals.iter().any(|f| f.name == "name"),
                        "Expected local 'name' in paused locals: {:?}",
                        paused.locals
                    );
                    saw_paused = true;
                    client.debug_continue().expect("debug_continue");
                }
                Some(HostEvent::RunFinished(fin)) => {
                    assert!(fin.success, "Debug run failed: {:?}", fin.diagnostics);
                    finished_ok = true;
                    break;
                }
                Some(_) => continue,
                None => break,
            }
        }

        assert!(saw_paused, "Did not receive debug/paused");
        assert!(finished_ok, "Did not receive run/finished after continue");
    }
    #[test]
    fn live_integration_completion_description() {
        let client = HostClient::spawn().expect("spawn RoslynRust.Core.Host");
        let mut initialized = false;
        for _ in 0..20 {
            if let Some(HostEvent::Initialized(_)) = client.recv_event_timeout(Duration::from_secs(10)) {
                initialized = true;
                break;
            }
        }
        assert!(initialized, "Host did not return Initialized");
        let sample = "Console.";
        client.update_document("file:///desc.csx", sample, None, None).expect("update_document");
        client.complete("file:///desc.csx", sample.len()).expect("complete");
        let mut kinds_ok = false;
        for _ in 0..20 {
            match client.recv_event_timeout(Duration::from_secs(10)) {
                Some(HostEvent::Completions { items, .. }) => {
                    let wl = items.iter().find(|i| i.label == "WriteLine").expect("WriteLine completion");
                    assert_eq!(wl.kind, "method");
                    kinds_ok = true;
                    break;
                }
                Some(_) => continue,
                None => break,
            }
        }
        assert!(kinds_ok);
        client
            .completion_description("file:///desc.csx", sample.len(), "WriteLine")
            .expect("completion_description");
        let mut got = None;
        for _ in 0..20 {
            match client.recv_event_timeout(Duration::from_secs(10)) {
                Some(HostEvent::CompletionDescription { label, text, .. }) => {
                    assert_eq!(label, "WriteLine");
                    got = Some(text);
                    break;
                }
                Some(_) => continue,
                None => break,
            }
        }
        let text = got.expect("description event").expect("description text");
        assert!(text.contains("WriteLine"), "unexpected description: {text}");
    }

}
