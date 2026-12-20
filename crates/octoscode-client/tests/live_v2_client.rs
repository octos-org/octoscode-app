//! Live end-to-end verification of `octoscode-transport` + `octoscode-client`
//! typed domain RPCs against a real Octos 3.0 (`octos-ui/v2`) `octos serve --solo`.
//!
//! Marked `#[ignore]` so default `cargo test` stays offline/hermetic.
//! Invoke explicitly:
//!
//! ```sh
//! OCTOS_LIVE_BIN=/path/to/octos cargo test -p octoscode-client --test live_v2_client -- --ignored --nocapture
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
    DiffPreviewGetResult, PermissionProfileListParams, PermissionProfileMode,
    PermissionProfileSetParams, PermissionProfileUpdate, SessionDeleteParams, SessionForkParams,
    SessionHydrateParams, SessionOpenParams, SessionRollbackParams, SessionTitleSetParams,
};
use octoscode_client::domains::config::{CapabilitiesList, CapabilitiesListParams};
use octoscode_client::domains::profile::{
    LlmCatalog, LlmCatalogParams, LlmInferenceOverrides, LlmProvisionParams, LlmRouteSelection,
    LlmSelection, LlmUpsert, PermissionProfileList, PermissionProfileSet, ProfileLlmDelete,
    ProfileLlmDeleteParams, ProfileLlmList, ProfileLlmListParams, ProfileLlmSelect,
    ProfileLlmSelectParams, SkillsList, SkillsListParams, WorkspaceCreate, WorkspaceCreateParams,
    WorkspaceList, WorkspaceListParams,
};
use octoscode_client::domains::session::{
    SessionDelete, SessionFork, SessionHydrate, SessionList, SessionListParams, SessionRollback,
    SessionStatusRead, SessionStatusReadParams, SessionTitleSet,
};
use octoscode_client::domains::tool::{McpStatusList, McpStatusListParams, ToolStatusList};
use octoscode_client::features::missing_coding_session_requirements;
use octoscode_client::Client;
use serde_json::{json, Value};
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
        assert!(out.status.success(), "git {args:?} failed");
    };
    run(&["init", "-q"]);
    run(&["config", "user.email", "test@example.com"]);
    run(&["config", "user.name", "Octos Test"]);
    std::fs::write(dir.join("readme.md"), "# Demo\nhello\n").expect("write readme");
    run(&["add", "readme.md"]);
    run(&["commit", "-q", "-m", "initial"]);
    std::fs::write(dir.join("readme.md"), "# Demo\nhello v2\n").expect("modify readme");
}

async fn spawn_live_octos(bin: &str) -> LiveOctos {
    let port = free_port();
    let temp_root = std::env::temp_dir().join(format!(
        "octos-live-client-v2-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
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
    assert!(resp.status().is_success());
    let body: Value = resp.json().await.expect("solo json");
    (
        body["token"].as_str().expect("token").to_owned(),
        body["user"]["id"].as_str().expect("user.id").to_owned(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires OCTOS_LIVE_BIN pointing to an Octos 3.0 binary"]
async fn live_octos_v2_client_typed_domains_round_trip() {
    let Ok(bin) = std::env::var("OCTOS_LIVE_BIN") else {
        eprintln!("OCTOS_LIVE_BIN not set; skipping live_octos_v2_client_typed_domains_round_trip");
        return;
    };
    let live = spawn_live_octos(&bin).await;
    let (token, profile_id) = solo_login(&live.base_url).await;
    let ws_str = live.workspace.to_string_lossy().into_owned();

    let cfg = TransportConfig {
        base_url: Url::parse(&live.base_url).expect("parse base_url"),
        bearer: SecretString::new(&token),
        profile_id: ProfileId::new(&profile_id),
        cursor: None,
        cursor_file: None,
        requested_capabilities: Capabilities::requested(),
        workspace_cwd: Some(ws_str.clone()),
        local_kernel: false,
    };
    let (cmd_tx, mut evt_rx) = ws::spawn(cfg);
    let client = Client::new(cmd_tx.clone());

    // Wait until WS reaches Handshaking / Live.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(Some(TransportEvent::ConnectionState(
            ConnectionState::Handshaking | ConnectionState::Live,
        ))) = tokio::time::timeout(Duration::from_secs(5), evt_rx.recv()).await
        {
            break;
        }
    }

    // 1. Typed CapabilitiesList + coding session requirements check!
    let caps = client
        .call::<CapabilitiesList>(CapabilitiesListParams {})
        .await
        .expect("CapabilitiesList")
        .capabilities;
    let missing =
        missing_coding_session_requirements(&caps.supported_methods, &caps.supported_features);
    assert!(
        missing.is_empty(),
        "coding session requirements should be satisfied on Octos 3.0, missing: {missing:?}"
    );
    eprintln!(
        "1. CapabilitiesList + coding gate OK ({} methods)",
        caps.supported_methods.len()
    );

    // 2. Typed WorkspaceList + WorkspaceCreate
    let wl = client
        .call::<WorkspaceList>(WorkspaceListParams {
            path: Some(ws_str.clone()),
        })
        .await
        .expect("WorkspaceList");
    assert_eq!(wl.canonical_path, ws_str);
    let wc = client
        .call::<WorkspaceCreate>(WorkspaceCreateParams {
            parent: ws_str.clone(),
            name: "client-sub".to_owned(),
        })
        .await
        .expect("WorkspaceCreate");
    assert!(Path::new(&wc.canonical_path).is_dir());
    eprintln!(
        "2. WorkspaceList + WorkspaceCreate OK -> {}",
        wc.canonical_path
    );

    // 3. Open session + verify embedded capabilities on SessionOpenResult
    let sid = format!("{profile_id}:api:typed-main");
    cmd_tx
        .send(OutboundCommand::OpenSession(SessionOpenParams {
            session_id: SessionKey(sid.clone()),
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
    let opened = loop {
        match tokio::time::timeout(Duration::from_secs(10), evt_rx.recv())
            .await
            .expect("open timeout")
            .expect("evt channel")
        {
            TransportEvent::RpcResult(LifecycleResult::SessionOpen(r)) => break r,
            TransportEvent::RpcError { method, error, .. } => {
                panic!("RpcError during open ({method}): {error:?}");
            }
            _ => {}
        }
    };
    let open_missing = missing_coding_session_requirements(
        &opened.opened.capabilities.supported_methods,
        &opened.opened.capabilities.supported_features,
    );
    assert!(
        open_missing.is_empty(),
        "session/open embedded capabilities failed coding gate: {open_missing:?}"
    );
    eprintln!("3. SessionOpen + embedded capabilities OK");

    let drain = tokio::spawn(async move { while evt_rx.recv().await.is_some() {} });

    // 4. Typed SessionHydrate + SessionList + SessionTitleSet + SessionStatusRead
    let hyd = client
        .call::<SessionHydrate>(SessionHydrateParams {
            session_id: SessionKey(sid.clone()),
            message_cursor: None,
            after: None,
            include: vec![
                "messages".into(),
                "turns".into(),
                "pending_approvals".into(),
            ],
        })
        .await
        .expect("SessionHydrate");
    assert_eq!(hyd.session_id.0, sid);

    let list = client
        .call::<SessionList>(SessionListParams {
            cwd: Some(ws_str.clone()),
            profile_id: Some(profile_id.clone()),
        })
        .await
        .expect("SessionList");
    assert_eq!(list.workspace_root.as_deref(), Some(ws_str.as_str()));
    assert!(list.sessions.iter().any(|s| s.id == sid));

    let titled = client
        .call::<SessionTitleSet>(SessionTitleSetParams {
            session_id: sid.clone(),
            title: "Typed V2 Chat".to_owned(),
        })
        .await
        .expect("SessionTitleSet");
    assert_eq!(titled.title, "Typed V2 Chat");

    let status = client
        .call::<SessionStatusRead>(SessionStatusReadParams {
            session_id: sid.clone(),
        })
        .await
        .expect("SessionStatusRead");
    assert_eq!(status.session_id, sid);
    eprintln!("4. SessionHydrate + SessionList + SessionTitleSet + SessionStatusRead OK");

    // 5. Typed PermissionProfileList + PermissionProfileSet
    let plist = client
        .call::<PermissionProfileList>(PermissionProfileListParams {
            session_id: SessionKey(sid.clone()),
        })
        .await
        .expect("PermissionProfileList");
    assert_eq!(plist.session_id.0, sid);
    let pset = client
        .call::<PermissionProfileSet>(PermissionProfileSetParams {
            session_id: SessionKey(sid.clone()),
            update: PermissionProfileUpdate {
                mode: Some(PermissionProfileMode::ReadOnly),
                network: None,
                approval_policy: None,
            },
            runtime_mode: None,
        })
        .await
        .expect("PermissionProfileSet");
    assert!(pset.applied);
    assert_eq!(pset.current.mode, PermissionProfileMode::ReadOnly);
    eprintln!("5. PermissionProfileList + PermissionProfileSet OK");

    // 6. diff/workspace/get -> typed DiffPreviewGetResult
    let diff_raw = client
        .request("diff/workspace/get", json!({ "session_id": &sid }))
        .await
        .expect("diff/workspace/get");
    let diff: DiffPreviewGetResult =
        serde_json::from_value(diff_raw).expect("DiffPreviewGetResult");
    assert!(diff.preview.files.iter().any(|f| f.path == "readme.md"));
    eprintln!("6. DiffWorkspaceGet -> DiffPreviewGetResult OK");

    // 7. Typed LlmCatalog + LlmUpsert + ProfileLlmList + ProfileLlmSelect + ProfileLlmDelete
    let cat = client
        .call::<LlmCatalog>(LlmCatalogParams {})
        .await
        .expect("LlmCatalog");
    assert!(!cat.families.is_empty());
    let fam = &cat.families[0];
    let fam_id = fam.id.clone();
    let model_id = fam
        .models
        .first()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "test-model".to_owned());
    let up = client
        .call::<LlmUpsert>(LlmProvisionParams {
            profile_id: Some(profile_id.clone()),
            selection: LlmSelection {
                family_id: fam_id.clone(),
                model_id: model_id.clone(),
                route: LlmRouteSelection::default(),
                inference: LlmInferenceOverrides::default(),
            },
            api_key: Some("sk-test-key-1234".to_owned()),
            set_primary: Some(true),
        })
        .await
        .expect("LlmUpsert");
    assert!(up.applied);

    let llm_list = client
        .call::<ProfileLlmList>(ProfileLlmListParams {
            profile_id: Some(profile_id.clone()),
            session_id: Some(sid.clone()),
        })
        .await
        .expect("ProfileLlmList");
    assert!(llm_list.models.iter().any(|m| m.model == model_id));

    let sel = client
        .call::<ProfileLlmSelect>(ProfileLlmSelectParams {
            session_id: sid.clone(),
            profile_id: Some(profile_id.clone()),
            model_id: model_id.clone(),
            family_id: fam_id.clone(),
            route_id: None,
        })
        .await
        .expect("ProfileLlmSelect");
    assert!(sel.applied);

    let route_id = llm_list
        .primary
        .as_ref()
        .and_then(|p| p.route.route_id.clone())
        .unwrap_or_default();
    let del = client
        .call::<ProfileLlmDelete>(ProfileLlmDeleteParams {
            profile_id: Some(profile_id.clone()),
            model_id: model_id.clone(),
            family_id: fam_id.clone(),
            route_id,
        })
        .await
        .expect("ProfileLlmDelete");
    assert!(del.applied);
    eprintln!(
        "7. LlmCatalog + LlmUpsert + ProfileLlmList + ProfileLlmSelect + ProfileLlmDelete OK"
    );

    // 8. Typed McpStatusList + ToolStatusList + SkillsList
    let mcp = client
        .call::<McpStatusList>(McpStatusListParams {
            session_id: sid.clone(),
            profile_id: profile_id.clone(),
            include_disabled: true,
        })
        .await
        .expect("McpStatusList");
    assert_eq!(mcp.session_id, sid);
    let tools = client
        .call::<ToolStatusList>(ToolStatusList {
            session_id: sid.clone(),
            profile_id: profile_id.clone(),
            include_denied: true,
        })
        .await
        .expect("ToolStatusList");
    let _ = tools.tools.len();
    let skills = client
        .call::<SkillsList>(SkillsListParams {
            profile_id: Some(profile_id.clone()),
        })
        .await
        .expect("SkillsList");
    let _ = skills.skills.len();
    eprintln!("8. McpStatusList + ToolStatusList + SkillsList OK");

    // 9. Typed SessionFork + SessionRollback + SessionDelete
    let forked = client
        .call::<SessionFork>(SessionForkParams {
            session_id: SessionKey(sid.clone()),
            new_chat_id: "typed-fork".to_owned(),
            copy_messages: None,
        })
        .await
        .expect("SessionFork");
    assert_eq!(forked.parent_session_id.0, sid);

    let rb = client
        .call::<SessionRollback>(SessionRollbackParams {
            session_id: forked.new_session_id.clone(),
            num_turns: 1,
        })
        .await
        .expect("SessionRollback");
    assert_eq!(rb.thread.session_id, forked.new_session_id);

    let _ = client
        .call::<SessionDelete>(SessionDeleteParams {
            session_id: forked.new_session_id.0,
        })
        .await
        .expect("SessionDelete");
    eprintln!("9. SessionFork + SessionRollback + SessionDelete OK");

    let _ = cmd_tx.send(OutboundCommand::Disconnect).await;
    let _ = drain.await;
}
