//! Live OUP v2 (`octos-ui/v2`, Octos 3.0) compatibility integration test.
//!
//! Marked `#[ignore]` so default `cargo test` stays offline/hermetic.
//! Invoke explicitly against a built Octos 3.0 binary:
//!
//! ```sh
//! OCTOS_LIVE_BIN=/path/to/octos cargo test -p octoscode-transport --test live_v2_compat -- --ignored --nocapture
//! ```

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use octos_app_transport::{
    ws, Capabilities, ConnectionState, LifecycleResult, OutboundCommand, ProfileId, SecretString,
    TransportConfig, TransportEvent,
};
use octos_core::SessionKey;
use octos_ui_protocol::ui_protocol::{
    DiffPreviewGetResult, RpcError, SessionForkResult, SessionHydrateResult, SessionOpenParams,
    SessionRollbackResult,
};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use url::Url;

struct LiveOctos {
    child: Child,
    base_url: String,
    temp_root: PathBuf,
    workspace: PathBuf,
}

impl Drop for LiveOctos {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.temp_root);
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().expect("local_addr").port()
}

fn init_git_workspace(dir: &Path) {
    std::fs::create_dir_all(dir).expect("create workspace dir");
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init", "-q"]);
    run(&["config", "user.email", "test@example.com"]);
    run(&["config", "user.name", "Octos Test"]);
    std::fs::write(dir.join("hello.txt"), "line one\nline two\n").expect("write hello.txt");
    run(&["add", "hello.txt"]);
    run(&["commit", "-q", "-m", "initial"]);
    // Leave an unstaged edit so `diff/workspace/get` returns a real unified diff.
    std::fs::write(
        dir.join("hello.txt"),
        "line one\nline two updated\nline three\n",
    )
    .expect("modify hello.txt");
}

async fn spawn_live_octos(bin: &str) -> LiveOctos {
    let port = free_port();
    let temp_root = std::env::temp_dir().join(format!(
        "octos-live-v2-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    let data_dir = temp_root.join("data");
    let workspace = temp_root.join("repo");
    std::fs::create_dir_all(&data_dir).expect("create data_dir");
    init_git_workspace(&workspace);
    let workspace = std::fs::canonicalize(&workspace).unwrap_or(workspace);

    let child = Command::new(bin)
        .args([
            "serve",
            "--solo",
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "--data-dir",
            data_dir.to_str().expect("utf-8 data_dir"),
            "--workspace",
            workspace.to_str().expect("utf-8 workspace"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {bin}: {e}"));

    let base_url = format!("http://127.0.0.1:{port}");
    let live = LiveOctos {
        child,
        base_url: base_url.clone(),
        temp_root,
        workspace,
    };

    // Wait for HTTP readiness via `/healthz`.
    let http = reqwest::Client::new();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Ok(resp) = http.get(format!("{base_url}/healthz")).send().await {
            if resp.status().is_success() {
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "octos serve did not become ready on {base_url}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    live
}

async fn solo_login(base_url: &str) -> (String, String) {
    let resp = reqwest::Client::new()
        .post(format!("{base_url}/api/auth/solo"))
        .json(&json!({}))
        .send()
        .await
        .expect("POST /api/auth/solo");
    assert!(
        resp.status().is_success(),
        "solo login status: {}",
        resp.status()
    );
    let body: Value = resp.json().await.expect("solo login json");
    let token = body["token"].as_str().expect("solo token").to_owned();
    let user_id = body["user"]["id"]
        .as_str()
        .expect("solo user.id")
        .to_owned();
    (token, user_id)
}

async fn rpc(
    cmd_tx: &mpsc::Sender<OutboundCommand>,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    let (tx, rx) = oneshot::channel();
    cmd_tx
        .send(OutboundCommand::Request {
            method: method.to_owned(),
            params,
            reply: tx,
        })
        .await
        .expect("send request");
    tokio::time::timeout(Duration::from_secs(10), rx)
        .await
        .unwrap_or_else(|_| panic!("timeout waiting for {method}"))
        .expect("oneshot closed")
}

fn make_cfg(base_url: &str, token: &str, profile: &str) -> TransportConfig {
    TransportConfig {
        base_url: Url::parse(base_url).expect("parse base_url"),
        bearer: SecretString::new(token),
        profile_id: ProfileId::new(profile),
        cursor: None,
        cursor_file: None,
        requested_capabilities: Capabilities::requested(),
        workspace_cwd: None,
        local_kernel: false,
    }
}

async fn wait_for_handshaking_or_live(events: &mut mpsc::Receiver<TransportEvent>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(Some(TransportEvent::ConnectionState(
            ConnectionState::Handshaking | ConnectionState::Live,
        ))) = tokio::time::timeout(Duration::from_secs(5), events.recv()).await
        {
            return;
        }
    }
    panic!("WS transport did not connect in time");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires OCTOS_LIVE_BIN pointing to an Octos 3.0 binary"]
async fn live_octos_v2_transport_full_compat() {
    let Ok(bin) = std::env::var("OCTOS_LIVE_BIN") else {
        eprintln!("OCTOS_LIVE_BIN not set; skipping live_octos_v2_transport_full_compat");
        return;
    };
    let live = spawn_live_octos(&bin).await;
    let (token, profile_id) = solo_login(&live.base_url).await;
    let ws_str = live.workspace.to_string_lossy().into_owned();
    eprintln!(
        "live octos up at {} profile={} workspace={}",
        live.base_url, profile_id, ws_str
    );

    // Verify 3.0 REST `/api/auth/me`, `/api/upload`, and `/api/files?handle=...`.
    let http = reqwest::Client::new();
    let me: Value = http
        .get(format!("{}/api/auth/me", live.base_url))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("GET /api/auth/me")
        .json()
        .await
        .expect("auth/me json");
    assert_eq!(me["user_id"].as_str(), Some(profile_id.as_str()));

    let part = reqwest::multipart::Part::bytes(b"hello-upload".to_vec())
        .file_name("note.txt")
        .mime_str("text/plain")
        .unwrap();
    let upload_resp: Value = http
        .post(format!("{}/api/upload", live.base_url))
        .header("Authorization", format!("Bearer {token}"))
        .multipart(reqwest::multipart::Form::new().part("file", part))
        .send()
        .await
        .expect("POST /api/upload")
        .json()
        .await
        .expect("upload json");
    let handle = upload_resp["handle"].as_str().expect("v2 upload handle");
    assert!(
        handle.starts_with("up/"),
        "unexpected upload handle: {handle}"
    );
    let downloaded = http
        .get(format!("{}/api/files", live.base_url))
        .header("Authorization", format!("Bearer {token}"))
        .query(&[("handle", handle)])
        .send()
        .await
        .expect("GET /api/files?handle")
        .bytes()
        .await
        .expect("downloaded bytes");
    assert_eq!(downloaded.as_ref(), b"hello-upload");

    // ------------------------------------------------------------------
    // Connection 1: capabilities-first handshake + full RPC round-trip
    // ------------------------------------------------------------------
    let (cmd_tx, mut evt_rx) = ws::spawn(make_cfg(&live.base_url, &token, &profile_id));
    wait_for_handshaking_or_live(&mut evt_rx).await;

    // 1. config/capabilities/list
    let caps = rpc(&cmd_tx, "config/capabilities/list", json!({}))
        .await
        .expect("config/capabilities/list");
    assert_eq!(caps["capabilities"]["version"]["protocol"], "octos-ui/v2");
    let features = caps["capabilities"]["supported_features"]
        .as_array()
        .expect("supported_features");
    assert!(features.iter().any(|f| f == "projection.envelope.v2"));
    assert!(features.iter().any(|f| f == "state.session_hydrate.v1"));
    assert!(features.iter().any(|f| f == "auxiliary.rest_to_ws.v1"));
    let methods = caps["capabilities"]["supported_methods"]
        .as_array()
        .expect("supported_methods");
    assert!(methods.iter().any(|m| m == "profile/skills/list"));
    eprintln!("1. config/capabilities/list OK ({} methods)", methods.len());

    // 2. onboarding/workspace_list + onboarding/workspace_create
    let ws_list = rpc(
        &cmd_tx,
        "onboarding/workspace_list",
        json!({ "path": &ws_str }),
    )
    .await
    .expect("onboarding/workspace_list");
    assert_eq!(ws_list["canonical_path"].as_str(), Some(ws_str.as_str()));
    let ws_created = rpc(
        &cmd_tx,
        "onboarding/workspace_create",
        json!({ "parent": &ws_str, "name": "sub-project" }),
    )
    .await
    .expect("onboarding/workspace_create");
    let sub_ws = ws_created["canonical_path"]
        .as_str()
        .expect("created workspace canonical_path")
        .to_owned();
    assert!(
        Path::new(&sub_ws).is_dir(),
        "sub-project should exist on disk"
    );
    eprintln!("2. onboarding/workspace_{{list,create}} OK -> {sub_ws}");

    // 3. session/open (via typed OutboundCommand::OpenSession)
    let client_sid = format!("{profile_id}:api:live-main");
    cmd_tx
        .send(OutboundCommand::OpenSession(SessionOpenParams {
            session_id: SessionKey(client_sid.clone()),
            session_ref: None,
            work_mode: None,
            topic: None,
            profile_id: Some(profile_id.clone()),
            cwd: Some(ws_str.clone()),
            sandbox: None,
            after: None,
            client_commands: None,
        }))
        .await
        .expect("send OpenSession");
    let open_res = loop {
        match tokio::time::timeout(Duration::from_secs(10), evt_rx.recv())
            .await
            .expect("session/open timeout")
            .expect("evt channel")
        {
            TransportEvent::RpcResult(LifecycleResult::SessionOpen(r)) => break r,
            TransportEvent::RpcError { method, error, .. } => {
                panic!("unexpected RpcError on {method}: {error:?}");
            }
            _ => {}
        }
    };
    assert_eq!(open_res.opened.session_id.0, client_sid);
    assert_eq!(
        open_res.opened.workspace_root.as_deref(),
        Some(ws_str.as_str())
    );
    assert_eq!(open_res.opened.capabilities.version.protocol, "octos-ui/v2");
    eprintln!("3. session/open OK -> {}", open_res.opened.session_id.0);

    // Keep draining transport events in the background while issuing generic RPCs.
    let drain_task = tokio::spawn(async move { while evt_rx.recv().await.is_some() {} });

    // 4. session/hydrate
    let hyd_val = rpc(
        &cmd_tx,
        "session/hydrate",
        json!({ "session_id": &client_sid, "include": ["messages", "turns", "pending_approvals"] }),
    )
    .await
    .expect("session/hydrate");
    let hyd: SessionHydrateResult =
        serde_json::from_value(hyd_val).expect("decode SessionHydrateResult");
    assert_eq!(hyd.session_id.0, client_sid);
    eprintln!("4. session/hydrate OK");

    // 5. session/list (both unscoped and cwd-scoped)
    let listed = rpc(
        &cmd_tx,
        "session/list",
        json!({ "cwd": &ws_str, "profile_id": &profile_id }),
    )
    .await
    .expect("session/list");
    assert_eq!(listed["workspace_root"].as_str(), Some(ws_str.as_str()));
    assert_eq!(listed["profile_id"].as_str(), Some(profile_id.as_str()));
    let rows = listed["sessions"].as_array().expect("sessions array");
    assert!(rows
        .iter()
        .any(|r| r["id"].as_str() == Some(client_sid.as_str())));
    eprintln!("5. session/list OK ({} rows)", rows.len());

    // 6. permission/profile/{list,set}
    let perm_list = rpc(
        &cmd_tx,
        "permission/profile/list",
        json!({ "session_id": &client_sid }),
    )
    .await
    .expect("permission/profile/list");
    assert!(perm_list["current"]["mode"].as_str().is_some());
    let perm_set = rpc(
        &cmd_tx,
        "permission/profile/set",
        json!({
            "session_id": &client_sid,
            "update": { "mode": "read_only" }
        }),
    )
    .await
    .expect("permission/profile/set");
    assert_eq!(perm_set["applied"], true);
    assert_eq!(perm_set["current"]["mode"], "read_only");
    let _ = rpc(
        &cmd_tx,
        "permission/profile/set",
        json!({
            "session_id": &client_sid,
            "update": { "mode": "workspace_write" }
        }),
    )
    .await
    .expect("permission/profile/set back");
    eprintln!("6. permission/profile/{{list,set}} OK");

    // 7. diff/workspace/get (real git unstaged diff on hello.txt!)
    let diff_val = rpc(
        &cmd_tx,
        "diff/workspace/get",
        json!({ "session_id": &client_sid }),
    )
    .await
    .expect("diff/workspace/get");
    let diff: DiffPreviewGetResult =
        serde_json::from_value(diff_val).expect("decode DiffPreviewGetResult");
    let preview = diff.preview;
    assert_eq!(preview.session_id.0, client_sid);
    assert!(
        preview
            .files
            .iter()
            .any(|f| f.path == "hello.txt" && !f.hunks.is_empty()),
        "expected parsed diff hunk for hello.txt, got: {:?}",
        preview.files
    );
    eprintln!(
        "7. diff/workspace/get OK ({} files parsed)",
        preview.files.len()
    );

    // 8. profile/llm/{catalog,upsert,list,select,delete}
    let catalog = rpc(&cmd_tx, "profile/llm/catalog", json!({}))
        .await
        .expect("profile/llm/catalog");
    let families = catalog["families"]
        .as_object()
        .expect("catalog families object");
    assert!(!families.is_empty(), "expected non-empty LLM catalog");
    let (fam_id, fam_val) = families.iter().next().unwrap();
    let model_id = fam_val["models"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|m| m["id"].as_str())
        .unwrap_or("test-model")
        .to_owned();

    let upserted = rpc(
        &cmd_tx,
        "profile/llm/upsert",
        json!({
            "profile_id": &profile_id,
            "selection": {
                "family_id": fam_id,
                "model_id": &model_id,
                "api_key": "sk-test-dummy-key-1234"
            }
        }),
    )
    .await
    .expect("profile/llm/upsert");
    assert_eq!(upserted["applied"], true);

    let llm_list = rpc(
        &cmd_tx,
        "profile/llm/list",
        json!({ "session_id": &client_sid, "profile_id": &profile_id }),
    )
    .await
    .expect("profile/llm/list");
    assert_eq!(llm_list["session_id"].as_str(), Some(client_sid.as_str()));
    let models = llm_list["models"].as_array().expect("models array");
    assert!(
        models
            .iter()
            .any(|m| m["model"].as_str() == Some(model_id.as_str())),
        "expected upserted model {model_id} in {models:?}"
    );

    let selected = rpc(
        &cmd_tx,
        "profile/llm/select",
        json!({
            "session_id": &client_sid,
            "profile_id": &profile_id,
            "family_id": fam_id,
            "model_id": &model_id
        }),
    )
    .await
    .expect("profile/llm/select");
    assert_eq!(selected["applied"], true);
    eprintln!(
        "8. profile/llm/{{catalog,upsert,list,select}} OK (family={fam_id} model={model_id})"
    );

    // 9. mcp/status/list, tool/status/list, profile/skills/list, session/files.list
    let mcp = rpc(
        &cmd_tx,
        "mcp/status/list",
        json!({ "session_id": &client_sid, "profile_id": &profile_id }),
    )
    .await
    .expect("mcp/status/list");
    assert_eq!(mcp["session_id"].as_str(), Some(client_sid.as_str()));
    assert!(mcp["summary"].is_object());

    let tools = rpc(
        &cmd_tx,
        "tool/status/list",
        json!({ "session_id": &client_sid, "profile_id": &profile_id, "include_denied": true }),
    )
    .await
    .expect("tool/status/list");
    assert_eq!(tools["session_id"].as_str(), Some(client_sid.as_str()));
    assert!(tools["tools"].is_array());

    let skills = rpc(
        &cmd_tx,
        "profile/skills/list",
        json!({ "session_id": &client_sid, "profile_id": &profile_id }),
    )
    .await
    .expect("profile/skills/list");
    assert!(skills["skills"].is_array());

    let files = rpc(
        &cmd_tx,
        "session/files.list",
        json!({ "session_id": &client_sid }),
    )
    .await
    .expect("session/files.list");
    assert!(files["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["name"] == "hello.txt"));
    eprintln!("9. mcp/status/list, tool/status/list, profile/skills/list, session/files.list OK");

    // 10. session/fork + session/rollback + session/delete
    let fork_val = rpc(
        &cmd_tx,
        "session/fork",
        json!({ "session_id": &client_sid, "new_chat_id": "branched-chat" }),
    )
    .await
    .expect("session/fork");
    let forked: SessionForkResult =
        serde_json::from_value(fork_val).expect("decode SessionForkResult");
    assert_eq!(forked.parent_session_id.0, client_sid);
    assert!(
        forked.new_session_id.0.contains(":api:"),
        "bare ses_ fork should be aliased for catalog.rs, got {}",
        forked.new_session_id.0
    );

    let rb_val = rpc(
        &cmd_tx,
        "session/rollback",
        json!({ "session_id": &forked.new_session_id.0, "num_turns": 1 }),
    )
    .await
    .expect("session/rollback");
    let rb: SessionRollbackResult =
        serde_json::from_value(rb_val).expect("decode SessionRollbackResult");
    assert_eq!(rb.thread.session_id.0, forked.new_session_id.0);

    let _ = rpc(
        &cmd_tx,
        "session/delete",
        json!({ "session_id": &forked.new_session_id.0 }),
    )
    .await
    .expect("session/delete");
    eprintln!("10. session/{{fork,rollback,delete}} OK");

    // Verify 3.0 REST workspace file read (`GET /api/files?session_id=...&path=hello.txt`).
    let ws_file = http
        .get(format!("{}/api/files", live.base_url))
        .header("Authorization", format!("Bearer {token}"))
        .query(&[("session_id", client_sid.as_str()), ("path", "hello.txt")])
        .send()
        .await
        .expect("GET /api/files workspace file")
        .text()
        .await
        .expect("workspace file text");
    assert!(
        ws_file.contains("line two updated"),
        "unexpected workspace file: {ws_file}"
    );

    let _ = cmd_tx.send(OutboundCommand::Disconnect).await;
    let _ = drain_task.await;

    // ------------------------------------------------------------------
    // Connection 2: Start::Restore flow (session/open first, no caps call!)
    // Opens a brand-new session targeting `sub_ws` (different from server's
    // default `--workspace`) so auto-detection exercises the full
    // delete -> caps -> corrective reopen path against the real server!
    // ------------------------------------------------------------------
    let (cmd_tx2, mut evt_rx2) = ws::spawn(make_cfg(&live.base_url, &token, &profile_id));
    wait_for_handshaking_or_live(&mut evt_rx2).await;
    let sub_sid = format!("{profile_id}:api:live-sub");
    cmd_tx2
        .send(OutboundCommand::OpenSessionTracked {
            params: SessionOpenParams {
                session_id: SessionKey(sub_sid.clone()),
                session_ref: None,
                work_mode: None,
                topic: None,
                profile_id: Some(profile_id.clone()),
                cwd: Some(sub_ws.clone()),
                sandbox: None,
                after: None,
                client_commands: None,
            },
            generation: 42,
        })
        .await
        .expect("send OpenSessionTracked");

    let (got_res, got_caps) = loop {
        match tokio::time::timeout(Duration::from_secs(10), evt_rx2.recv())
            .await
            .expect("tracked open timeout")
            .expect("evt2 channel")
        {
            TransportEvent::SessionOpenTracked {
                session_id,
                generation,
                result,
                capabilities,
            } => {
                assert_eq!(session_id, sub_sid);
                assert_eq!(generation, 42);
                break (result, capabilities);
            }
            TransportEvent::SessionOpenTrackedError { error, .. } => {
                panic!("tracked open failed: {error:?}");
            }
            _ => {}
        }
    };
    let expected_sub = std::fs::canonicalize(&sub_ws)
        .unwrap_or_else(|_| PathBuf::from(&sub_ws))
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        got_res.opened.workspace_root.as_deref(),
        Some(expected_sub.as_str())
    );
    assert!(got_caps.typed_approvals);
    assert!(got_caps.session_workspace_cwd);
    assert!(got_caps.session_hydrate);
    assert!(got_caps.auxiliary_rest_to_ws);
    eprintln!("11. Auto-detect on session/open (Start::Restore + cwd recovery) OK");

    // ------------------------------------------------------------------
    // Revoke token via `POST /api/auth/logout` and verify next RPC emits
    // `TransportEvent::AuthExpired` + `ConnectionState::Failed`!
    // ------------------------------------------------------------------
    let logout = http
        .post(format!("{}/api/auth/logout", live.base_url))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("POST /api/auth/logout");
    assert!(
        logout.status().is_success(),
        "logout failed: {}",
        logout.status()
    );

    let (tx_after_logout, _rx_after_logout) = oneshot::channel();
    cmd_tx2
        .send(OutboundCommand::Request {
            method: "session/list".to_owned(),
            params: json!({}),
            reply: tx_after_logout,
        })
        .await
        .expect("send post-logout request");

    let mut saw_auth_expired = false;
    let mut saw_failed = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !(saw_auth_expired && saw_failed) {
        match tokio::time::timeout(Duration::from_secs(5), evt_rx2.recv()).await {
            Ok(Some(TransportEvent::AuthExpired)) => saw_auth_expired = true,
            Ok(Some(TransportEvent::ConnectionState(ConnectionState::Failed))) => saw_failed = true,
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(
        saw_auth_expired,
        "expected TransportEvent::AuthExpired after logout"
    );
    assert!(
        saw_failed,
        "expected ConnectionState::Failed after AuthExpired"
    );
    eprintln!("12. Post-logout -32003 -> TransportEvent::AuthExpired + Failed OK");

    let _ = cmd_tx2.send(OutboundCommand::Disconnect).await;
}
