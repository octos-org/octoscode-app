//! OUP v2 (`octos-ui/v2`, Octos 3.0) wire translator.
//!
//! OctosCode's client and store speak OUP v1 (`octos-ui/v1alpha1`) types.
//! When connected to an Octos 2.x server the transport stays in [`Protocol::V1`]
//! (pure pass-through). When the server advertises `octos-ui/v2` — via
//! `config/capabilities/list`, `server/instance.get`, or a `{ "session": ... }`
//! `session/open` reply — the connection switches to [`Protocol::V2`] and
//! translates requests, responses, and push notifications at the transport edge.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use chrono::Utc;
use octos_ui_protocol::ui_protocol::{
    DiffPreview, DiffPreviewFile, DiffPreviewFileStatus, DiffPreviewGetResult,
    DiffPreviewGetStatus, DiffPreviewHunk, DiffPreviewLine, DiffPreviewLineKind, DiffPreviewSource,
    PreviewId, RpcError,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

pub(crate) const OUP_V2_PROTOCOL: &str = "octos-ui/v2";

/// Active wire protocol for a connection.
#[derive(Default)]
pub(crate) enum Protocol {
    /// Octos 2.x (`octos-ui/v1alpha1`) — 100% pass-through.
    #[default]
    V1,
    /// Octos 3.0 (`octos-ui/v2`) — translates OUP v2 <-> OUP v1.
    V2(Box<V2State>),
}

/// Captured fields of an outbound `session/open` while still in `Protocol::V1`,
/// so an auto-detected v2 `{ "session": ... }` reply can preserve client scope
/// and recover `cwd` / aliased `ses_...` ids cleanly.
#[derive(Debug, Clone)]
pub(crate) struct OpenProbe {
    pub(crate) client_session_id: String,
    pub(crate) cwd: Option<String>,
    pub(crate) profile_id: Option<String>,
}

/// Per-request context carried on [`crate::proto::PendingRequest`] in v2 mode
/// so response translation can echo client-scoped ids and parameters.
#[derive(Debug, Clone, Default)]
pub(crate) struct V2RequestCtx {
    pub(crate) client_method: String,
    pub(crate) wire_method: String,
    pub(crate) client_session_id: Option<String>,
    pub(crate) wire_session_id: Option<String>,
    pub(crate) profile_id: Option<String>,
    pub(crate) cwd: Option<String>,
    pub(crate) client_turn_id: Option<Uuid>,
    pub(crate) client_interaction_id: Option<String>,
    pub(crate) preview_id: Option<String>,
    pub(crate) include: Vec<String>,
    pub(crate) after_seq: Option<i64>,
    pub(crate) num_turns: Option<u32>,
    pub(crate) dropped_turns: u32,
    pub(crate) llm_family_id: Option<String>,
    pub(crate) llm_model_id: Option<String>,
    pub(crate) llm_route_id: Option<String>,
    pub(crate) skill_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SessionMeta {
    pub(crate) profile_id: String,
    pub(crate) workspace_root: String,
    pub(crate) permission_profile: String,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) envelope_seq: u64,
    pub(crate) segment_idx: u64,
    pub(crate) active_turn_wire_id: Option<String>,
    pub(crate) user_msg_seqs: Vec<i64>,
}

#[derive(Debug, Clone)]
pub(crate) struct CachedLlmRoute {
    pub(crate) id: String,
    pub(crate) profile_id: String,
    pub(crate) provider: String,
    pub(crate) label: String,
    pub(crate) base_url: String,
    pub(crate) has_api_key: bool,
    pub(crate) models: Vec<String>,
    pub(crate) is_default: bool,
}

#[derive(Default)]
struct BiMap<K, V> {
    fwd: HashMap<K, V>,
    rev: HashMap<V, K>,
}

impl<K, V> BiMap<K, V>
where
    K: Eq + std::hash::Hash + Clone,
    V: Eq + std::hash::Hash + Clone,
{
    fn insert(&mut self, k: K, v: V) {
        if let Some(old_v) = self.fwd.insert(k.clone(), v.clone()) {
            self.rev.remove(&old_v);
        }
        if let Some(old_k) = self.rev.insert(v, k) {
            self.fwd.remove(&old_k);
        }
    }

    fn get_fwd(&self, k: &K) -> Option<&V> {
        self.fwd.get(k)
    }

    fn get_rev(&self, v: &V) -> Option<&K> {
        self.rev.get(v)
    }
}

/// Connection-scoped OUP v2 translation state.
#[derive(Default)]
pub(crate) struct V2State {
    pub(crate) capabilities: Option<Value>,
    turn_ids: BiMap<String, Uuid>,
    pending_turn_start: HashMap<String, VecDeque<Uuid>>,
    interaction_ids: BiMap<String, Uuid>,
    question_item_ids: HashMap<String, Vec<String>>,
    session_ids: BiMap<String, String>,
    session_meta: HashMap<String, SessionMeta>,
    llm_routes_cache: Vec<CachedLlmRoute>,
    last_profile_id: Option<String>,
    last_opened_client_session: Option<String>,
    /// Strictly monotonic gap-free sequence on `thread_id: "main"`.
    main_envelope_seq: u64,
    /// Monotonic sequence for synthesized hydrate replay envelopes.
    replay_envelope_seq: u64,
}

impl V2State {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    // ---- session id aliasing ----------------------------------------------

    /// Extract a bare 3.0 `ses_...` id from an aliased `<profile>:api:ses_...`.
    pub(crate) fn extract_ses_suffix(client_sid: &str) -> Option<&str> {
        let (_, rest) = client_sid.split_once(":api:")?;
        rest.starts_with("ses_").then_some(rest)
    }

    /// Resolve a client-facing session id to the Octos 3.0 wire session id.
    pub(crate) fn wire_session_id(&mut self, client_sid: &str) -> String {
        if let Some(wire) = self.session_ids.get_rev(&client_sid.to_owned()) {
            return wire.clone();
        }
        if let Some(ses) = Self::extract_ses_suffix(client_sid) {
            let wire = ses.to_owned();
            self.session_ids.insert(wire.clone(), client_sid.to_owned());
            return wire;
        }
        client_sid.to_owned()
    }

    /// Resolve an Octos 3.0 wire session id to the client-facing session id.
    /// Pre-existing bare `ses_...` sessions (no `:`) are aliased to
    /// `<profile>:api:<wire_sid>` so `catalog.rs` never drops them.
    pub(crate) fn client_session_id(
        &mut self,
        wire_sid: &str,
        profile_hint: Option<&str>,
    ) -> String {
        if let Some(client) = self.session_ids.get_fwd(&wire_sid.to_owned()) {
            return client.clone();
        }
        if wire_sid.contains(':') {
            return wire_sid.to_owned();
        }
        let profile = profile_hint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                self.session_meta
                    .get(wire_sid)
                    .map(|m| m.profile_id.clone())
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| self.last_profile_id.clone())
            .unwrap_or_else(|| "local".to_owned());
        let aliased = format!("{profile}:api:{wire_sid}");
        self.session_ids
            .insert(wire_sid.to_owned(), aliased.clone());
        aliased
    }

    pub(crate) fn register_session_alias(&mut self, wire_sid: &str, client_sid: &str) {
        if !wire_sid.is_empty() && !client_sid.is_empty() && wire_sid != client_sid {
            self.session_ids
                .insert(wire_sid.to_owned(), client_sid.to_owned());
        }
    }

    // ---- turn id mapping --------------------------------------------------

    pub(crate) fn queue_turn_start(&mut self, wire_sid: &str, client_uuid: Uuid) {
        self.pending_turn_start
            .entry(wire_sid.to_owned())
            .or_default()
            .push_back(client_uuid);
    }

    pub(crate) fn cancel_queued_turn_start(&mut self, wire_sid: &str, client_uuid: Uuid) {
        if let Some(q) = self.pending_turn_start.get_mut(wire_sid) {
            if let Some(pos) = q.iter().position(|u| *u == client_uuid) {
                q.remove(pos);
            }
        }
    }

    /// Bind an Octos 3.0 `turn_id` (`trn_...`) to a client `Uuid`.
    /// Consumes the oldest queued client UUID for `wire_sid` on whichever arrives
    /// first (`turn/start` reply or early `turn/started` notification).
    pub(crate) fn bind_turn(&mut self, wire_sid: &str, wire_tid: &str) -> Uuid {
        if let Some(u) = self.turn_ids.get_fwd(&wire_tid.to_owned()) {
            return *u;
        }
        let uuid = self
            .pending_turn_start
            .get_mut(wire_sid)
            .and_then(VecDeque::pop_front)
            .or_else(|| Uuid::parse_str(wire_tid).ok())
            .unwrap_or_else(Uuid::new_v4);
        self.turn_ids.insert(wire_tid.to_owned(), uuid);
        uuid
    }

    pub(crate) fn wire_turn_id(&self, client_tid: &str) -> Option<String> {
        let uuid = Uuid::parse_str(client_tid).ok()?;
        self.turn_ids.get_rev(&uuid).cloned()
    }

    // ---- interaction (approval / question) id mapping ---------------------

    pub(crate) fn bind_interaction(&mut self, wire_id: &str) -> Uuid {
        if let Some(u) = self.interaction_ids.get_fwd(&wire_id.to_owned()) {
            return *u;
        }
        let uuid = Uuid::parse_str(wire_id).unwrap_or_else(|_| Uuid::new_v4());
        self.interaction_ids.insert(wire_id.to_owned(), uuid);
        uuid
    }

    pub(crate) fn wire_interaction_id(&self, client_id: &str) -> Option<String> {
        let uuid = Uuid::parse_str(client_id).ok()?;
        self.interaction_ids.get_rev(&uuid).cloned()
    }

    // ---- session metadata -------------------------------------------------

    fn upsert_session_meta_from_summary(&mut self, summary: &Value) -> (String, String) {
        let wire_sid = summary
            .get("session_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let profile_id = summary
            .get("profile_id")
            .and_then(Value::as_str)
            .unwrap_or("local")
            .to_owned();
        let workspace_root = summary
            .get("workspace_root")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let permission_profile = summary
            .get("permission_profile")
            .and_then(Value::as_str)
            .unwrap_or("sandbox")
            .to_owned();
        let model = summary
            .get("model")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let effort = summary
            .get("effort")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        if !profile_id.is_empty() {
            self.last_profile_id = Some(profile_id.clone());
        }
        if !wire_sid.is_empty() {
            let entry = self.session_meta.entry(wire_sid.clone()).or_default();
            entry.profile_id = profile_id.clone();
            entry.workspace_root = workspace_root;
            entry.permission_profile = permission_profile;
            entry.model = model;
            entry.effort = effort;
        }
        (wire_sid, profile_id)
    }

    fn next_main_envelope(
        &mut self,
        wire_sid: &str,
        client_sid: &str,
        turn_uuid: Uuid,
        event_seq: u64,
        payload: Value,
    ) -> (String, Value) {
        self.main_envelope_seq += 1;
        let seq = self.main_envelope_seq;
        let meta = self.session_meta.entry(wire_sid.to_owned()).or_default();
        meta.envelope_seq = seq;
        let cursor_seq = event_seq.max(seq);
        (
            "projection/envelope".to_owned(),
            json!({
                "session_id": client_sid,
                "thread_id": "main",
                "turn_id": turn_uuid.to_string(),
                "seq": seq,
                "cursor": { "stream": client_sid, "seq": cursor_seq },
                "payload": payload,
            }),
        )
    }

    fn next_replay_seq(&mut self) -> u64 {
        self.replay_envelope_seq += 1;
        self.replay_envelope_seq
    }

    // ---- capabilities -----------------------------------------------------

    pub(crate) fn translate_and_cache_capabilities(&mut self, result: &Value) -> Value {
        let caps = result.get("capabilities").unwrap_or(result);
        let mut supported_methods: Vec<String> = caps
            .get("supported_methods")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let has_method = |list: &[String], name: &str| list.iter().any(|m| m == name);
        let push_unique = |list: &mut Vec<String>, name: &str| {
            if !list.iter().any(|m| m == name) {
                list.push(name.to_owned());
            }
        };

        if has_method(&supported_methods, "skill/list") {
            push_unique(&mut supported_methods, "profile/skills/list");
        }
        if has_method(&supported_methods, "skill/install") {
            push_unique(&mut supported_methods, "profile/skills/install");
        }
        if has_method(&supported_methods, "skill/remove") {
            push_unique(&mut supported_methods, "profile/skills/remove");
        }

        let mut supported_notifications: Vec<String> = caps
            .get("supported_notifications")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        push_unique(&mut supported_notifications, "projection/envelope");

        let mut supported_features: Vec<String> = caps
            .get("supported_features")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        push_unique(&mut supported_features, "projection.envelope.v2");
        push_unique(&mut supported_features, "state.session_hydrate.v1");
        push_unique(&mut supported_features, "auxiliary.rest_to_ws.v1");
        if has_method(&supported_methods, "permission/profile/list") {
            push_unique(&mut supported_features, "permission.profile.v1");
        }
        if has_method(&supported_methods, "profile/local/create") {
            push_unique(&mut supported_features, "profile.local_create.v1");
        }

        let translated = json!({
            "protocol": OUP_V2_PROTOCOL,
            "schema_version": 2,
            "version": {
                "protocol": OUP_V2_PROTOCOL,
                "schema_version": 2,
                "jsonrpc": "2.0"
            },
            "capabilities_schema_version": caps
                .get("capabilities_schema_version")
                .and_then(Value::as_u64)
                .unwrap_or(2),
            "supported_methods": supported_methods,
            "supported_notifications": supported_notifications,
            "supported_features": supported_features,
            "unsupported": [],
        });
        self.capabilities = Some(translated.clone());
        json!({ "capabilities": translated })
    }

    pub(crate) fn capabilities_or_default(&self) -> Value {
        if let Some(c) = &self.capabilities {
            return c.clone();
        }
        json!({
            "protocol": OUP_V2_PROTOCOL,
            "schema_version": 2,
            "version": {
                "protocol": OUP_V2_PROTOCOL,
                "schema_version": 2,
                "jsonrpc": "2.0"
            },
            "capabilities_schema_version": 2,
            "supported_methods": [
                "config/capabilities/list",
                "session/open",
                "session/list",
                "session/hydrate",
                "session/status/read",
                "session/title.set",
                "session/delete",
                "session/fork",
                "session/rollback",
                "turn/start",
                "turn/interrupt",
                "turn/state/get",
                "approval/respond",
                "approval/scopes/list",
                "user_question/respond",
                "permission/profile/list",
                "permission/profile/set",
                "session/files.list",
                "diff/preview/get",
                "diff/workspace/get",
                "onboarding/workspace_list",
                "onboarding/workspace_create",
                "profile/local/create",
                "profile/llm/catalog",
                "profile/llm/list",
                "profile/llm/upsert",
                "profile/llm/delete",
                "profile/llm/select",
                "profile/llm/fetch_models",
                "profile/llm/test",
                "mcp/status/list",
                "tool/status/list",
                "skill/list",
                "skill/install",
                "skill/remove",
                "profile/skills/list",
                "profile/skills/install",
                "profile/skills/remove"
            ],
            "supported_notifications": [
                "projection/envelope",
                "turn/started",
                "turn/completed",
                "turn/error",
                "message/delta",
                "message/reasoning_delta",
                "tool/started",
                "tool/progress",
                "tool/completed",
                "approval/requested",
                "approval/decided",
                "approval/auto_resolved",
                "approval/cancelled",
                "user_question/requested",
                "user_question/cancelled",
                "file/attached",
                "plan/updated",
                "warning",
                "protocol/replay_lossy"
            ],
            "supported_features": [
                "approval.typed.v1",
                "session.workspace_cwd.v1",
                "state.session_hydrate.v1",
                "state.turn_state_get.v1",
                "projection.envelope.v2",
                "auxiliary.rest_to_ws.v1",
                "user_question.v1",
                "plan.todos.v1",
                "permission.profile.v1",
                "onboarding.workspace_browse.v1",
                "profile.local_create.v1"
            ],
            "unsupported": []
        })
    }

    // ---- outbound request translation -------------------------------------

    /// Translate a client (v1) RPC request into an Octos 3.0 (v2) wire method,
    /// wire params, and response-translation context.
    pub(crate) fn translate_request(
        &mut self,
        method: &str,
        params: &Value,
    ) -> (String, Value, V2RequestCtx) {
        let mut ctx = V2RequestCtx {
            client_method: method.to_owned(),
            wire_method: method.to_owned(),
            ..Default::default()
        };

        let wire_params = match method {
            "config/capabilities/list" | "server/shutdown" | "profile/llm/catalog" => json!({}),

            "session/open" => {
                let client_sid = params
                    .get("session_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let wire_sid = client_sid.as_deref().map(|s| self.wire_session_id(s));
                let cwd = params
                    .get("cwd")
                    .or_else(|| params.get("workspace_root"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                ctx.client_session_id = client_sid;
                ctx.wire_session_id = wire_sid.clone();
                ctx.cwd = cwd.clone();
                ctx.profile_id = profile_id.clone();

                let mut body = Map::new();
                if let Some(sid) = wire_sid {
                    body.insert("session_id".into(), Value::String(sid));
                }
                if let Some(pid) = profile_id {
                    body.insert("profile_id".into(), Value::String(pid));
                }
                if let Some(ws) = cwd {
                    body.insert("workspace_root".into(), Value::String(ws));
                }
                if let Some(title) = params.get("title").and_then(Value::as_str) {
                    body.insert("title".into(), Value::String(title.to_owned()));
                }
                Value::Object(body)
            }

            "session/hydrate" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let after_seq = params
                    .pointer("/after/seq")
                    .and_then(Value::as_i64)
                    .or_else(|| params.get("after_seq").and_then(Value::as_i64));
                let include: Vec<String> = params
                    .get("include")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                ctx.include = include;
                ctx.after_seq = after_seq;

                let mut body = Map::new();
                body.insert("session_id".into(), Value::String(wire_sid));
                if let Some(seq) = after_seq {
                    body.insert("after_seq".into(), json!(seq));
                }
                Value::Object(body)
            }

            "session/list" => {
                let cwd = params
                    .get("cwd")
                    .or_else(|| params.get("workspace_root"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                ctx.cwd = cwd.clone();
                ctx.profile_id = profile_id;

                let mut body = Map::new();
                if let Some(ws) = cwd {
                    body.insert("workspace_root".into(), Value::String(ws));
                }
                if let Some(limit) = params.get("limit").and_then(Value::as_u64) {
                    body.insert("limit".into(), json!(limit));
                }
                Value::Object(body)
            }

            "session/delete" | "session/status/read" | "approval/scopes/list" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                json!({ "session_id": wire_sid })
            }

            "session/title.set" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let title = str_field(params, "title");
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                json!({ "session_id": wire_sid, "title": title })
            }

            "session/rollback" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let num_turns = params.get("num_turns").and_then(Value::as_u64).unwrap_or(1) as u32;
                let (to_seq, dropped_turns) = self.compute_rollback_seq(&wire_sid, num_turns);
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                ctx.num_turns = Some(num_turns);
                ctx.dropped_turns = dropped_turns;
                json!({ "session_id": wire_sid, "to_seq": to_seq })
            }

            "session/fork" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let new_chat_id = params
                    .get("new_chat_id")
                    .or_else(|| params.get("title"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let copy_messages = params.get("copy_messages").and_then(Value::as_i64);
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());

                let mut body = Map::new();
                body.insert("session_id".into(), Value::String(wire_sid));
                if let Some(title) = new_chat_id {
                    body.insert("title".into(), Value::String(title));
                }
                if let Some(n) = copy_messages {
                    body.insert("up_to_seq".into(), json!(n));
                }
                Value::Object(body)
            }

            "session/files.list" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());

                let mut body = Map::new();
                body.insert("session_id".into(), Value::String(wire_sid));
                if let Some(path) = params
                    .get("prefix")
                    .or_else(|| params.get("path"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    body.insert("path".into(), Value::String(path.to_owned()));
                }
                if let Some(cursor) = params.get("cursor").and_then(Value::as_str) {
                    body.insert("cursor".into(), Value::String(cursor.to_owned()));
                }
                if let Some(limit) = params.get("limit").and_then(Value::as_u64) {
                    body.insert("limit".into(), json!(limit));
                }
                Value::Object(body)
            }

            "turn/start" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let client_turn_uuid = params
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .and_then(|s| Uuid::parse_str(s).ok())
                    .unwrap_or_else(Uuid::new_v4);
                self.queue_turn_start(&wire_sid, client_turn_uuid);
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                ctx.client_turn_id = Some(client_turn_uuid);

                let input_text = match params.get("input") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Array(items)) => items
                        .iter()
                        .filter_map(|item| item.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };

                let media: Vec<Value> = params
                    .get("media")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|m| {
                                let handle = m
                                    .get("handle")
                                    .or_else(|| m.get("path"))
                                    .and_then(Value::as_str)?;
                                let filename = m
                                    .get("filename")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| {
                                        handle.rsplit('/').next().unwrap_or("attachment")
                                    });
                                let mut obj = Map::new();
                                obj.insert("handle".into(), Value::String(handle.to_owned()));
                                obj.insert("filename".into(), Value::String(filename.to_owned()));
                                if let Some(mime) = m
                                    .get("mime_type")
                                    .or_else(|| m.get("mime"))
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.is_empty())
                                {
                                    obj.insert("mime_type".into(), Value::String(mime.to_owned()));
                                }
                                if let Some(sz) = m.get("size_bytes").and_then(Value::as_u64) {
                                    obj.insert("size_bytes".into(), json!(sz));
                                }
                                Some(Value::Object(obj))
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                let mut body = Map::new();
                body.insert("session_id".into(), Value::String(wire_sid));
                body.insert("input".into(), Value::String(input_text));
                if !media.is_empty() {
                    body.insert("media".into(), Value::Array(media));
                }
                if let Some(effort) = params
                    .get("reasoning_effort")
                    .or_else(|| params.get("effort"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    body.insert("effort".into(), Value::String(effort.to_owned()));
                }
                Value::Object(body)
            }

            "turn/interrupt" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let wire_tid = params
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .and_then(|t| self.wire_turn_id(t));
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                let mut body = Map::new();
                body.insert("session_id".into(), Value::String(wire_sid));
                if let Some(tid) = wire_tid {
                    body.insert("turn_id".into(), Value::String(tid));
                }
                Value::Object(body)
            }

            "turn/state/get" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                ctx.client_turn_id = params
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .and_then(|s| Uuid::parse_str(s).ok());
                json!({ "session_id": wire_sid })
            }

            "approval/respond" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let client_aid = str_field(params, "approval_id");
                let request_id = self
                    .wire_interaction_id(&client_aid)
                    .unwrap_or_else(|| client_aid.clone());
                let raw_decision = str_field(params, "decision");
                let raw_scope = params
                    .get("approval_scope")
                    .or_else(|| params.get("scope"))
                    .and_then(Value::as_str);
                let v2_decision = match raw_decision.as_str() {
                    "deny" => "deny",
                    "allow_session" => "allow_session",
                    "allow_once" => "allow_once",
                    _ if raw_scope == Some("session") => "allow_session",
                    _ => "allow_once",
                };
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                ctx.client_interaction_id = Some(client_aid);

                let mut body = Map::new();
                body.insert("session_id".into(), Value::String(wire_sid));
                body.insert("request_id".into(), Value::String(request_id));
                body.insert("decision".into(), Value::String(v2_decision.to_owned()));
                Value::Object(body)
            }

            "user_question/respond" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let client_qid = str_field(params, "question_id");
                let request_id = self
                    .wire_interaction_id(&client_qid)
                    .unwrap_or_else(|| client_qid.clone());
                let answers = self.translate_question_answers(&request_id, params.get("answers"));
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                ctx.client_interaction_id = Some(client_qid);
                json!({
                    "session_id": wire_sid,
                    "request_id": request_id,
                    "answers": answers,
                })
            }

            "permission/profile/list" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                if wire_sid.is_empty() {
                    json!({})
                } else {
                    json!({ "session_id": wire_sid })
                }
            }

            "permission/profile/set" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let mode = params
                    .pointer("/update/mode")
                    .or_else(|| params.get("profile"))
                    .and_then(Value::as_str);
                let v2_profile = match mode {
                    Some("read_only" | "read-only" | "readonly") => "read_only",
                    Some("workspace_write" | "workspace-write" | "sandbox") => "sandbox",
                    Some("danger_full_access" | "danger-full-access" | "full" | "full_access") => {
                        "full"
                    }
                    _ => self
                        .session_meta
                        .get(&wire_sid)
                        .map(|m| m.permission_profile.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("sandbox"),
                };
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                json!({ "session_id": wire_sid, "profile": v2_profile })
            }

            "diff/preview/get" | "diff/workspace/get" => {
                let client_sid = str_field(params, "session_id");
                let wire_sid = self.wire_session_id(&client_sid);
                let preview_id = params
                    .get("preview_id")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                ctx.client_session_id = Some(client_sid);
                ctx.wire_session_id = Some(wire_sid.clone());
                ctx.preview_id = preview_id;

                let mut body = Map::new();
                body.insert("session_id".into(), Value::String(wire_sid));
                if method == "diff/preview/get" {
                    if let Some(path) = params.get("path").and_then(Value::as_str) {
                        body.insert("path".into(), Value::String(path.to_owned()));
                    }
                }
                Value::Object(body)
            }

            "onboarding/workspace_list" => {
                let mut body = Map::new();
                if let Some(path) = params.get("path").and_then(Value::as_str) {
                    body.insert("path".into(), Value::String(path.to_owned()));
                }
                Value::Object(body)
            }

            "onboarding/workspace_create" => {
                let path = if let Some(p) = params.get("path").and_then(Value::as_str) {
                    p.to_owned()
                } else {
                    let parent = str_field(params, "parent");
                    let name = str_field(params, "name");
                    join_posix_path(&parent, &name)
                };
                json!({ "path": path })
            }

            "profile/local/create" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        params
                            .get("requested_id")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                    })
                    .or_else(|| {
                        params
                            .get("username")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                    });
                let mut body = Map::new();
                if let Some(n) = name {
                    body.insert("name".into(), Value::String(n.to_owned()));
                }
                if let Some(ws) = params.get("workspace_root").and_then(Value::as_str) {
                    body.insert("workspace_root".into(), Value::String(ws.to_owned()));
                }
                Value::Object(body)
            }

            "profile/llm/list" => {
                let session_id = params
                    .get("session_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                ctx.client_session_id = session_id;
                ctx.profile_id = profile_id.clone();

                let mut body = Map::new();
                if let Some(pid) = profile_id {
                    body.insert("profile_id".into(), Value::String(pid));
                }
                Value::Object(body)
            }

            "profile/llm/upsert" => {
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let sel = params.get("selection").unwrap_or(params);
                let provider = sel
                    .get("family_id")
                    .or_else(|| sel.get("provider"))
                    .and_then(Value::as_str)
                    .unwrap_or("openai")
                    .to_owned();
                let model_id = sel
                    .get("model_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let route = sel.get("route");
                let raw_route_id = route
                    .and_then(|r| r.get("route_id"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && *s != "__official__" && *s != "default");
                let base_url = route
                    .and_then(|r| r.get("base_url"))
                    .or_else(|| params.get("base_url"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let label = route
                    .and_then(|r| r.get("label"))
                    .or_else(|| params.get("label"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);

                let cached = self.find_cached_route(
                    raw_route_id,
                    Some(&provider),
                    base_url.as_deref(),
                    model_id.as_deref(),
                );
                let existing_id = raw_route_id
                    .map(ToOwned::to_owned)
                    .or_else(|| cached.as_ref().map(|r| r.id.clone()));

                let mut models: Vec<String> = Vec::new();
                if let Some(m) = &model_id {
                    models.push(m.clone());
                }
                if let Some(arr) = params.get("models").and_then(Value::as_array) {
                    for m in arr.iter().filter_map(Value::as_str) {
                        if !models.iter().any(|x| x == m) {
                            models.push(m.to_owned());
                        }
                    }
                }
                if let Some(c) = &cached {
                    for m in &c.models {
                        if !models.iter().any(|x| x == m) {
                            models.push(m.clone());
                        }
                    }
                }

                ctx.profile_id = profile_id.clone();
                ctx.llm_family_id = Some(provider.clone());
                ctx.llm_model_id = model_id;

                let mut body = Map::new();
                if let Some(id) = existing_id {
                    body.insert("id".into(), Value::String(id));
                }
                if let Some(pid) = profile_id {
                    body.insert("profile_id".into(), Value::String(pid));
                }
                body.insert("provider".into(), Value::String(provider));
                if let Some(l) = label {
                    body.insert("label".into(), Value::String(l));
                }
                if let Some(url) = base_url {
                    body.insert("base_url".into(), Value::String(url));
                }
                if let Some(key) = params
                    .get("api_key")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    body.insert("api_key".into(), Value::String(key.to_owned()));
                }
                body.insert("models".into(), json!(models));
                let is_default = params
                    .get("set_primary")
                    .or_else(|| params.get("is_default"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                body.insert("is_default".into(), Value::Bool(is_default));
                Value::Object(body)
            }

            "profile/llm/delete" => {
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let raw_route_id = params
                    .get("route_id")
                    .or_else(|| params.get("id"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                let family_id = params.get("family_id").and_then(Value::as_str);
                let model_id = params.get("model_id").and_then(Value::as_str);

                let target_id = self
                    .find_cached_route(raw_route_id, family_id, None, model_id)
                    .map(|r| r.id)
                    .or_else(|| raw_route_id.map(ToOwned::to_owned))
                    .unwrap_or_default();

                ctx.profile_id = profile_id.clone();
                ctx.llm_route_id = Some(target_id.clone());

                let mut body = Map::new();
                body.insert("id".into(), Value::String(target_id));
                if let Some(pid) = profile_id {
                    body.insert("profile_id".into(), Value::String(pid));
                }
                Value::Object(body)
            }

            "profile/llm/select" => {
                let client_sid = str_field(params, "session_id");
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let family_id = params
                    .get("family_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let model_id = params
                    .get("model_id")
                    .or_else(|| params.get("model"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let raw_route_id = params
                    .get("route_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && *s != "__official__" && *s != "default");
                let resolved_route_id = self
                    .find_cached_route(
                        raw_route_id,
                        (!family_id.is_empty()).then_some(family_id.as_str()),
                        None,
                        (!model_id.is_empty()).then_some(model_id.as_str()),
                    )
                    .map(|r| r.id)
                    .or_else(|| raw_route_id.map(ToOwned::to_owned));

                ctx.client_session_id = Some(client_sid);
                ctx.profile_id = profile_id.clone();
                ctx.llm_family_id = Some(family_id);
                ctx.llm_model_id = Some(model_id.clone());
                ctx.llm_route_id = resolved_route_id.clone();

                let mut body = Map::new();
                if let Some(pid) = profile_id {
                    body.insert("profile_id".into(), Value::String(pid));
                }
                body.insert("model".into(), Value::String(model_id));
                if let Some(effort) = params
                    .get("effort")
                    .or_else(|| params.get("reasoning_effort"))
                    .and_then(Value::as_str)
                {
                    body.insert("effort".into(), Value::String(effort.to_owned()));
                }
                if let Some(rid) = resolved_route_id {
                    body.insert("route_id".into(), Value::String(rid));
                }
                Value::Object(body)
            }

            "profile/llm/test" | "profile/llm/fetch_models" => {
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let sel = params.get("selection").unwrap_or(params);
                let family_id = sel
                    .get("family_id")
                    .or_else(|| sel.get("provider"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let route = sel.get("route");
                let raw_route_id = route
                    .and_then(|r| r.get("route_id"))
                    .or_else(|| params.get("id"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && *s != "__official__" && *s != "default");
                let base_url = route
                    .and_then(|r| r.get("base_url"))
                    .or_else(|| params.get("base_url"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let cached_id = self
                    .find_cached_route(
                        raw_route_id,
                        family_id.as_deref(),
                        base_url.as_deref(),
                        None,
                    )
                    .map(|r| r.id);

                ctx.profile_id = profile_id.clone();
                ctx.llm_family_id = family_id.clone();

                let mut body = Map::new();
                if let Some(id) = cached_id {
                    body.insert("id".into(), Value::String(id));
                }
                if let Some(pid) = profile_id {
                    body.insert("profile_id".into(), Value::String(pid));
                }
                if let Some(prov) = family_id {
                    body.insert("provider".into(), Value::String(prov));
                }
                if let Some(url) = base_url {
                    body.insert("base_url".into(), Value::String(url));
                }
                if let Some(key) = params
                    .get("api_key")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    body.insert("api_key".into(), Value::String(key.to_owned()));
                }
                Value::Object(body)
            }

            "mcp/status/list" | "tool/status/list" => {
                let client_sid = str_field(params, "session_id");
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                ctx.client_session_id = Some(client_sid);
                ctx.profile_id = profile_id.clone();
                let mut body = Map::new();
                if let Some(pid) = profile_id {
                    body.insert("profile_id".into(), Value::String(pid));
                }
                Value::Object(body)
            }

            "profile/skills/list" => {
                ctx.wire_method = "skill/list".to_owned();
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                ctx.profile_id = profile_id.clone();
                let mut body = Map::new();
                if let Some(pid) = profile_id {
                    body.insert("profile_id".into(), Value::String(pid));
                }
                if let Some(ws) = self
                    .last_opened_client_session
                    .as_deref()
                    .and_then(|csid| {
                        let wsid = self
                            .session_ids
                            .get_rev(&csid.to_owned())
                            .map(String::as_str)
                            .unwrap_or(csid);
                        self.session_meta.get(wsid)
                    })
                    .map(|m| m.workspace_root.clone())
                    .filter(|s| !s.is_empty())
                {
                    body.insert("workspace_root".into(), Value::String(ws));
                }
                Value::Object(body)
            }

            "profile/skills/install" => {
                ctx.wire_method = "skill/install".to_owned();
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                ctx.profile_id = profile_id;
                let source = params
                    .get("repo")
                    .or_else(|| params.get("source"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mut body = Map::new();
                body.insert("source".into(), Value::String(source.to_owned()));
                if let Some(name) = params.get("name").and_then(Value::as_str) {
                    body.insert("name".into(), Value::String(name.to_owned()));
                }
                Value::Object(body)
            }

            "profile/skills/remove" => {
                ctx.wire_method = "skill/remove".to_owned();
                let profile_id = params
                    .get("profile_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let name = str_field(params, "name");
                ctx.profile_id = profile_id;
                ctx.skill_name = Some(name.clone());
                json!({ "name": name })
            }

            _ => {
                // Pass-through for native v2 methods (`goal/*`, `team/*`,
                // `skill/*`, `mcp/connector/*`, `session/search`, etc.),
                // translating `session_id` if present.
                let mut v = params.clone();
                if let Some(obj) = v.as_object_mut() {
                    if let Some(csid) = obj
                        .get("session_id")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    {
                        let wsid = self.wire_session_id(&csid);
                        ctx.client_session_id = Some(csid);
                        ctx.wire_session_id = Some(wsid.clone());
                        obj.insert("session_id".into(), Value::String(wsid));
                    }
                }
                v
            }
        };

        (ctx.wire_method.clone(), wire_params, ctx)
    }

    // ---- inbound response translation -------------------------------------

    /// Translate an Octos 3.0 RPC result into the 2.x result shape expected by
    /// `octoscode-transport` / `octoscode-client`.
    pub(crate) fn translate_response(&mut self, ctx: &V2RequestCtx, result: Value) -> Value {
        match ctx.client_method.as_str() {
            "config/capabilities/list" => self.translate_and_cache_capabilities(&result),

            "server/shutdown" => {
                let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(true);
                json!({ "stopping": ok })
            }

            "session/open" => self.translate_session_open_result(ctx, &result),

            "session/hydrate" => self.translate_session_hydrate_result(ctx, &result),

            "session/list" => self.translate_session_list_result(ctx, &result),

            "session/delete" => {
                if let Some(wsid) = &ctx.wire_session_id {
                    self.session_meta.remove(wsid);
                }
                json!({})
            }

            "session/title.set" => {
                let client_sid = ctx.client_session_id.clone().unwrap_or_else(|| {
                    let wsid = str_field(&result, "session_id");
                    self.client_session_id(&wsid, None)
                });
                let title = str_field(&result, "title");
                json!({ "session_id": client_sid, "title": title })
            }

            "session/status/read" => {
                let wire_sid = result
                    .get("session_id")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .or_else(|| ctx.wire_session_id.clone())
                    .unwrap_or_default();
                let client_sid = ctx
                    .client_session_id
                    .clone()
                    .unwrap_or_else(|| self.client_session_id(&wire_sid, None));
                let profile_id = self
                    .session_meta
                    .get(&wire_sid)
                    .map(|m| m.profile_id.clone())
                    .filter(|s| !s.is_empty())
                    .or_else(|| self.last_profile_id.clone());
                let running = result
                    .get("running")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                json!({
                    "session_id": client_sid,
                    "profile_id": profile_id,
                    "running": running,
                })
            }

            "session/fork" => {
                let session = result.get("session").unwrap_or(&result);
                let (fork_wire_sid, profile_id) = self.upsert_session_meta_from_summary(session);
                let fork_client_sid = self.client_session_id(&fork_wire_sid, Some(&profile_id));
                let parent_sid = ctx.client_session_id.clone().unwrap_or_default();
                let copied = session
                    .get("message_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u32;
                json!({
                    "new_session_id": fork_client_sid,
                    "parent_session_id": parent_sid,
                    "copied_messages": copied,
                })
            }

            "session/files.list" => {
                let files: Vec<Value> = result
                    .get("entries")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .map(|e| {
                                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("file");
                                let mut row = Map::new();
                                row.insert(
                                    "name".into(),
                                    e.get("name").cloned().unwrap_or(json!("")),
                                );
                                row.insert(
                                    "path".into(),
                                    e.get("path").cloned().unwrap_or(json!("")),
                                );
                                row.insert("kind".into(), Value::String(kind.to_owned()));
                                row.insert("is_dir".into(), Value::Bool(kind == "dir"));
                                if let Some(sz) = e.get("size_bytes").and_then(Value::as_u64) {
                                    row.insert("size_bytes".into(), json!(sz));
                                }
                                Value::Object(row)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let mut out = Map::new();
                out.insert("files".into(), Value::Array(files));
                if let Some(nc) = result.get("next_cursor").and_then(Value::as_str) {
                    out.insert("next_cursor".into(), Value::String(nc.to_owned()));
                }
                Value::Object(out)
            }

            "turn/start" => {
                let wire_sid = result
                    .get("session_id")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .or_else(|| ctx.wire_session_id.clone())
                    .unwrap_or_default();
                if let Some(wire_tid) = result.get("turn_id").and_then(Value::as_str) {
                    self.bind_turn(&wire_sid, wire_tid);
                    let meta = self.session_meta.entry(wire_sid).or_default();
                    meta.active_turn_wire_id = Some(wire_tid.to_owned());
                }
                json!({ "accepted": true })
            }

            "turn/interrupt" => {
                let interrupted = result
                    .get("interrupted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                json!({ "interrupted": interrupted })
            }

            "turn/state/get" => {
                let wire_sid = result
                    .get("session_id")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .or_else(|| ctx.wire_session_id.clone())
                    .unwrap_or_default();
                let client_sid = ctx
                    .client_session_id
                    .clone()
                    .unwrap_or_else(|| self.client_session_id(&wire_sid, None));
                let running = result
                    .get("running")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let active_client_tid = result
                    .get("active_turn_id")
                    .and_then(Value::as_str)
                    .map(|w| self.bind_turn(&wire_sid, w));
                let is_matching_active = running
                    && match (ctx.client_turn_id, active_client_tid) {
                        (Some(req), Some(act)) => req == act,
                        (None, Some(_)) => true,
                        _ => false,
                    };
                let turn_id = ctx
                    .client_turn_id
                    .or(active_client_tid)
                    .unwrap_or_else(Uuid::nil);
                let mut out = Map::new();
                out.insert("session_id".into(), Value::String(client_sid));
                out.insert("turn_id".into(), Value::String(turn_id.to_string()));
                out.insert(
                    "state".into(),
                    Value::String(
                        if is_matching_active {
                            "active"
                        } else {
                            "unknown"
                        }
                        .to_owned(),
                    ),
                );
                if let Some(ts) = result.get("started_at").filter(|v| !v.is_null()) {
                    out.insert("started_at".into(), ts.clone());
                }
                out.insert("thread_id".into(), Value::String("main".to_owned()));
                out.insert("committed_seqs".into(), json!([]));
                out.insert("running".into(), Value::Bool(is_matching_active));
                Value::Object(out)
            }

            "approval/respond" => {
                let approval_id = ctx
                    .client_interaction_id
                    .clone()
                    .unwrap_or_else(|| Uuid::nil().to_string());
                let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(true);
                json!({
                    "approval_id": approval_id,
                    "accepted": ok,
                    "status": "accepted",
                    "runtime_resumed": ok,
                })
            }

            "approval/scopes/list" => {
                let client_sid = ctx.client_session_id.clone().unwrap_or_default();
                let scopes: Vec<Value> = result
                    .get("scopes")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|item| {
                                let name = item.get("scope").and_then(Value::as_str)?;
                                Some(json!({
                                    "session_id": client_sid,
                                    "scope": "session",
                                    "scope_match": name,
                                    "decision": "approve",
                                }))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                json!({ "scopes": scopes })
            }

            "user_question/respond" => {
                let question_id = ctx
                    .client_interaction_id
                    .clone()
                    .unwrap_or_else(|| Uuid::nil().to_string());
                let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(true);
                json!({
                    "question_id": question_id,
                    "accepted": ok,
                    "runtime_resumed": ok,
                })
            }

            "permission/profile/list" => {
                let client_sid = ctx.client_session_id.clone().unwrap_or_default();
                let wire_sid = ctx.wire_session_id.as_deref().unwrap_or("");
                let current_raw = result
                    .get("current_profile")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        self.session_meta
                            .get(wire_sid)
                            .map(|m| m.permission_profile.as_str())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or("sandbox")
                    .to_owned();
                if !wire_sid.is_empty() {
                    let meta = self.session_meta.entry(wire_sid.to_owned()).or_default();
                    meta.permission_profile = current_raw.clone();
                }
                let current = permission_selection_json(&current_raw);
                json!({
                    "session_id": client_sid,
                    "current": current,
                    "profiles": [
                        permission_selection_json("read_only"),
                        permission_selection_json("sandbox"),
                        permission_selection_json("full"),
                    ],
                })
            }

            "permission/profile/set" => {
                let client_sid = ctx.client_session_id.clone().unwrap_or_default();
                let wire_sid = ctx.wire_session_id.as_deref().unwrap_or("");
                let profile_raw = result
                    .get("profile")
                    .and_then(Value::as_str)
                    .unwrap_or("sandbox");
                if !wire_sid.is_empty() {
                    let meta = self.session_meta.entry(wire_sid.to_owned()).or_default();
                    meta.permission_profile = profile_raw.to_owned();
                }
                let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(true);
                json!({
                    "session_id": client_sid,
                    "current": permission_selection_json(profile_raw),
                    "applied": ok,
                })
            }

            "diff/preview/get" | "diff/workspace/get" => {
                let client_sid = ctx.client_session_id.clone().unwrap_or_default();
                let diff_text = result.get("diff").and_then(Value::as_str).unwrap_or("");
                let files_changed: Vec<String> = result
                    .get("files_changed")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let files = parse_unified_diff(diff_text, &files_changed);
                let preview_uuid = ctx
                    .preview_id
                    .as_deref()
                    .and_then(|s| Uuid::parse_str(s).ok())
                    .unwrap_or_else(Uuid::new_v4);
                let title = if ctx.client_method == "diff/workspace/get" {
                    Some("Workspace uncommitted changes".to_owned())
                } else {
                    None
                };
                let parsed = DiffPreviewGetResult {
                    status: DiffPreviewGetStatus::Ready,
                    source: DiffPreviewSource::PendingStore,
                    preview: DiffPreview {
                        session_id: octos_core::SessionKey(client_sid),
                        preview_id: PreviewId(preview_uuid),
                        title,
                        files,
                    },
                };
                serde_json::to_value(parsed).unwrap_or_else(|_| json!({}))
            }

            "onboarding/workspace_list" => {
                let entries: Vec<Value> = result
                    .get("entries")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .map(|e| {
                                json!({
                                    "name": e.get("name").and_then(Value::as_str).unwrap_or(""),
                                    "path": e.get("path").and_then(Value::as_str).unwrap_or(""),
                                    "writable": true,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                json!({
                    "canonical_path": result.get("current_path").and_then(Value::as_str).unwrap_or(""),
                    "parent_path": result.get("parent_path").cloned().unwrap_or(Value::Null),
                    "writable": true,
                    "entries": entries,
                    "truncated": false,
                    "hidden_skipped": 0,
                })
            }

            "onboarding/workspace_create" => {
                json!({
                    "canonical_path": result.get("path").and_then(Value::as_str).unwrap_or(""),
                    "created": result.get("created").and_then(Value::as_bool).unwrap_or(false),
                })
            }

            "profile/local/create" => {
                let profile = result.get("profile");
                let user = result.get("user");
                let profile_id = profile
                    .and_then(|p| p.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("local");
                let user_id = user
                    .and_then(|u| u.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or(profile_id);
                let name = profile
                    .and_then(|p| p.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("Local");
                let username = user
                    .and_then(|u| u.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or(name);
                let email = user
                    .and_then(|u| u.get("email"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let created = result
                    .get("created")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.last_profile_id = Some(profile_id.to_owned());
                json!({
                    "profile_id": profile_id,
                    "user_id": user_id,
                    "name": name,
                    "username": username,
                    "email": email,
                    "created": created,
                    "runtime_mode": "solo",
                })
            }

            "profile/llm/catalog" => translate_llm_catalog(&result),

            "profile/llm/list" => self.translate_llm_list_result(ctx, &result),

            "profile/llm/upsert" => {
                let mut profile_id = ctx
                    .profile_id
                    .clone()
                    .or_else(|| self.last_profile_id.clone())
                    .unwrap_or_else(|| "local".to_owned());
                if let Some(route_val) = result.get("route") {
                    if let Some(route) = parse_cached_route(route_val) {
                        profile_id = route.profile_id.clone();
                        self.upsert_cached_route(route);
                    }
                }
                json!({
                    "profile_id": profile_id,
                    "applied": true,
                })
            }

            "profile/llm/delete" => {
                let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(false);
                if ok {
                    if let Some(id) = &ctx.llm_route_id {
                        self.llm_routes_cache.retain(|r| r.id != *id);
                    }
                }
                let profile_id = ctx
                    .profile_id
                    .clone()
                    .or_else(|| self.last_profile_id.clone())
                    .unwrap_or_else(|| "local".to_owned());
                let (primary, fallbacks) = self.build_configured_models(None);
                json!({
                    "profile_id": profile_id,
                    "primary": primary,
                    "fallbacks": fallbacks,
                    "applied": ok,
                })
            }

            "profile/llm/select" => {
                let client_sid = ctx.client_session_id.clone().unwrap_or_default();
                let profile = result.get("profile");
                let model = profile
                    .and_then(|p| p.get("default_model"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .or_else(|| ctx.llm_model_id.clone())
                    .unwrap_or_default();
                let family = ctx
                    .llm_family_id
                    .clone()
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        ctx.llm_route_id.as_deref().and_then(|rid| {
                            self.llm_routes_cache
                                .iter()
                                .find(|r| r.id == rid)
                                .map(|r| r.provider.clone())
                        })
                    })
                    .unwrap_or_else(|| "openai".to_owned());
                if let Some(rid) = &ctx.llm_route_id {
                    for r in &mut self.llm_routes_cache {
                        r.is_default = r.id == *rid;
                    }
                }
                json!({
                    "session_id": client_sid,
                    "selected": {
                        "model": model,
                        "provider": family,
                        "title": model,
                        "family": family,
                        "route": ctx.llm_route_id,
                        "selected": true,
                        "available": true,
                    },
                    "applied": true,
                })
            }

            "profile/llm/test" => {
                let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let msg = result
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or(if ok {
                        "Connection successful"
                    } else {
                        "Connection test failed"
                    });
                let profile_id = ctx
                    .profile_id
                    .clone()
                    .or_else(|| self.last_profile_id.clone())
                    .unwrap_or_else(|| "local".to_owned());
                json!({
                    "profile_id": profile_id,
                    "applied": ok,
                    "message": msg,
                    "error": if ok { Value::Null } else { Value::String(msg.to_owned()) },
                })
            }

            "profile/llm/fetch_models" => {
                let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let models = result
                    .get("models")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let reason = if ok {
                    Value::Null
                } else {
                    result.get("message").cloned().unwrap_or(Value::Null)
                };
                let profile_id = ctx
                    .profile_id
                    .clone()
                    .or_else(|| self.last_profile_id.clone())
                    .unwrap_or_else(|| "local".to_owned());
                json!({
                    "profile_id": profile_id,
                    "family_id": ctx.llm_family_id.clone().unwrap_or_default(),
                    "models": models,
                    "reason": reason,
                    "status": if ok { "ok" } else { "error" },
                })
            }

            "mcp/status/list" => {
                translate_mcp_status_list(ctx, &result, self.last_profile_id.as_deref())
            }

            "tool/status/list" => {
                translate_tool_status_list(ctx, &result, self.last_profile_id.as_deref())
            }

            "profile/skills/list" => {
                let profile_id = ctx
                    .profile_id
                    .clone()
                    .or_else(|| self.last_profile_id.clone())
                    .unwrap_or_else(|| "local".to_owned());
                let skills: Vec<Value> = result
                    .get("skills")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| {
                                let name = s.get("name").and_then(Value::as_str)?;
                                Some(json!({
                                    "name": name,
                                    "version": Value::Null,
                                    "tool_count": 0,
                                    "source_repo": s.get("path").cloned().unwrap_or(Value::Null),
                                }))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                json!({
                    "profile_id": profile_id,
                    "count": skills.len(),
                    "skills": skills,
                })
            }

            "profile/skills/install" => {
                let profile_id = ctx
                    .profile_id
                    .clone()
                    .or_else(|| self.last_profile_id.clone())
                    .unwrap_or_else(|| "local".to_owned());
                let name = result
                    .pointer("/skill/name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let installed = if name.is_empty() {
                    Vec::new()
                } else {
                    vec![Value::String(name.to_owned())]
                };
                json!({
                    "profile_id": profile_id,
                    "ok": true,
                    "installed": installed,
                    "skipped": [],
                    "deps_installed": [],
                })
            }

            "profile/skills/remove" => {
                let profile_id = ctx
                    .profile_id
                    .clone()
                    .or_else(|| self.last_profile_id.clone())
                    .unwrap_or_else(|| "local".to_owned());
                let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let removed = result
                    .get("name")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .or_else(|| ctx.skill_name.clone())
                    .unwrap_or_default();
                json!({
                    "profile_id": profile_id,
                    "ok": ok,
                    "removed": removed,
                    "message": if ok { "Removed" } else { "Not found" },
                })
            }

            _ => result,
        }
    }

    pub(crate) fn translate_session_open_result(
        &mut self,
        ctx: &V2RequestCtx,
        result: &Value,
    ) -> Value {
        let session = result.get("session").unwrap_or(result);
        let (wire_sid, profile_id) = self.upsert_session_meta_from_summary(session);
        let client_sid =
            if let Some(req_csid) = ctx.client_session_id.as_deref().filter(|s| !s.is_empty()) {
                self.register_session_alias(&wire_sid, req_csid);
                req_csid.to_owned()
            } else {
                self.client_session_id(&wire_sid, Some(&profile_id))
            };
        self.last_opened_client_session = Some(client_sid.clone());

        let workspace_root = session
            .get("workspace_root")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let cursor_seq = self
            .session_meta
            .get(&wire_sid)
            .map(|m| m.envelope_seq)
            .unwrap_or(0);
        let effort = session
            .get("effort")
            .and_then(Value::as_str)
            .and_then(normalize_reasoning_effort);

        let mut opened = Map::new();
        opened.insert("session_id".into(), Value::String(client_sid.clone()));
        if !profile_id.is_empty() {
            opened.insert("active_profile_id".into(), Value::String(profile_id));
        }
        if let Some(ws) = workspace_root {
            opened.insert("workspace_root".into(), Value::String(ws.to_owned()));
        }
        opened.insert(
            "cursor".into(),
            json!({ "stream": client_sid, "seq": cursor_seq }),
        );
        opened.insert("capabilities".into(), self.capabilities_or_default());
        if let Some(eff) = effort {
            opened.insert("reasoning_effort".into(), Value::String(eff.to_owned()));
        }

        let mut out = Map::new();
        out.insert("opened".into(), Value::Object(opened));
        if let Some(created) = result.get("created").and_then(Value::as_bool) {
            out.insert("created".into(), Value::Bool(created));
        }
        Value::Object(out)
    }

    pub(crate) fn translate_session_hydrate_result(
        &mut self,
        ctx: &V2RequestCtx,
        result: &Value,
    ) -> Value {
        let session = result.get("session").unwrap_or(&Value::Null);
        let (wire_sid_from_res, profile_id) = if session.is_object() {
            self.upsert_session_meta_from_summary(session)
        } else {
            (
                ctx.wire_session_id.clone().unwrap_or_default(),
                self.last_profile_id
                    .clone()
                    .unwrap_or_else(|| "local".to_owned()),
            )
        };
        let wire_sid = if !wire_sid_from_res.is_empty() {
            wire_sid_from_res
        } else {
            ctx.wire_session_id.clone().unwrap_or_default()
        };
        let client_sid = ctx
            .client_session_id
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.client_session_id(&wire_sid, Some(&profile_id)));

        let want_all = ctx.include.is_empty();
        let want_messages = want_all
            || ctx
                .include
                .iter()
                .any(|s| s == "messages" || s == "complete_messages");
        let want_turns = want_all || ctx.include.iter().any(|s| s == "turns");
        let want_approvals = want_all || ctx.include.iter().any(|s| s == "pending_approvals");

        let raw_messages = result
            .get("messages")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut max_msg_seq: u64 = 0;
        let mut user_msg_seqs: Vec<i64> = Vec::new();
        let mut hydrated_messages: Vec<Value> = Vec::new();
        let mut replayed_tool_envelopes: Vec<Value> = Vec::new();

        for msg in &raw_messages {
            let seq_i64 = msg.get("seq").and_then(Value::as_i64).unwrap_or(0);
            let seq_u64 = seq_i64.max(0) as u64;
            max_msg_seq = max_msg_seq.max(seq_u64);
            let role = msg
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("assistant");
            if role == "user" {
                user_msg_seqs.push(seq_i64);
            }
            let turn_uuid = msg
                .get("turn_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|wtid| self.bind_turn(&wire_sid, wtid));
            let thread_id = turn_uuid
                .map(|u| u.to_string())
                .unwrap_or_else(|| format!("msg-{seq_u64}"));

            let media: Vec<String> = msg
                .get("media")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| {
                            m.get("handle")
                                .or_else(|| m.get("path"))
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned)
                        })
                        .collect()
                })
                .unwrap_or_default();

            let mut hydrated_tool_calls: Vec<Value> = Vec::new();
            if let Some(tcs) = msg.get("tool_calls").and_then(Value::as_array) {
                for tc in tcs {
                    let call_id = str_field(tc, "tool_call_id");
                    let name = str_field(tc, "name");
                    if call_id.is_empty() || name.is_empty() {
                        continue;
                    }
                    hydrated_tool_calls.push(json!({
                        "tool_call_id": call_id,
                        "tool_name": name,
                    }));
                    let args_preview = tc
                        .get("arguments")
                        .filter(|v| !v.is_null())
                        .map(|v| truncate_chars(&v.to_string(), 700));
                    let start_seq = self.next_replay_seq();
                    replayed_tool_envelopes.push(json!({
                        "thread_id": "replay",
                        "seq": start_seq,
                        "cursor": { "stream": client_sid, "seq": start_seq },
                        "turn_id": thread_id,
                        "payload": {
                            "type": "tool_start",
                            "data": {
                                "tool_call_id": call_id,
                                "name": name,
                                "arguments_preview": args_preview,
                            }
                        }
                    }));
                    let is_err = tc.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                    let output_preview = tc
                        .get("output")
                        .and_then(Value::as_str)
                        .map(|s| truncate_chars(s, 2048));
                    let end_seq = self.next_replay_seq();
                    replayed_tool_envelopes.push(json!({
                        "thread_id": "replay",
                        "seq": end_seq,
                        "cursor": { "stream": client_sid, "seq": end_seq },
                        "turn_id": thread_id,
                        "payload": {
                            "type": "tool_end",
                            "data": {
                                "tool_call_id": call_id,
                                "status": if is_err { "error" } else { "complete" },
                                "output_preview": output_preview,
                            }
                        }
                    }));
                }
            }

            let mut row = Map::new();
            row.insert("seq".into(), json!(seq_u64));
            row.insert("role".into(), Value::String(role.to_owned()));
            row.insert("content".into(), Value::String(str_field(msg, "content")));
            if let Some(u) = turn_uuid {
                row.insert("turn_id".into(), Value::String(u.to_string()));
            }
            row.insert("thread_id".into(), Value::String(thread_id));
            row.insert(
                "persisted_at".into(),
                msg.get("created_at")
                    .cloned()
                    .unwrap_or_else(|| Value::String(Utc::now().to_rfc3339())),
            );
            if let Some(reasoning) = msg
                .get("reasoning")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                row.insert(
                    "reasoning_content".into(),
                    Value::String(reasoning.to_owned()),
                );
            }
            if let Some(mid) = msg.get("id").and_then(Value::as_str) {
                row.insert("message_id".into(), Value::String(mid.to_owned()));
            }
            if !media.is_empty() {
                row.insert("media".into(), json!(media));
            }
            if !hydrated_tool_calls.is_empty() {
                row.insert("tool_calls".into(), Value::Array(hydrated_tool_calls));
            }
            hydrated_messages.push(Value::Object(row));
        }

        // Only replace tracked user_msg_seqs on a full hydrate (after_seq absent).
        if ctx.after_seq.is_none() {
            let meta = self.session_meta.entry(wire_sid.clone()).or_default();
            meta.user_msg_seqs = user_msg_seqs;
        }

        let turn_state = result.get("turn_state").unwrap_or(&Value::Null);
        let mut hydrated_turns: Vec<Value> = Vec::new();
        if turn_state
            .get("running")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            if let Some(wtid) = turn_state.get("active_turn_id").and_then(Value::as_str) {
                let uuid = self.bind_turn(&wire_sid, wtid);
                let mut t = Map::new();
                t.insert("turn_id".into(), Value::String(uuid.to_string()));
                t.insert("state".into(), Value::String("active".to_owned()));
                if let Some(sa) = turn_state.get("started_at").filter(|v| !v.is_null()) {
                    t.insert("started_at".into(), sa.clone());
                }
                t.insert("thread_id".into(), Value::String("main".to_owned()));
                hydrated_turns.push(Value::Object(t));
            }
        }

        let pending_approvals: Vec<Value> = turn_state
            .get("pending_approvals")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|a| self.translate_approval_requested(&wire_sid, &client_sid, None, a))
                    .collect()
            })
            .unwrap_or_default();

        let pending_questions: Vec<Value> = turn_state
            .get("pending_questions")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|q| self.translate_question_requested(&wire_sid, &client_sid, None, q))
                    .collect()
            })
            .unwrap_or_default();

        let mut out = Map::new();
        out.insert("session_id".into(), Value::String(client_sid.clone()));
        out.insert(
            "cursor".into(),
            json!({ "stream": client_sid, "seq": max_msg_seq }),
        );
        if want_messages {
            out.insert("messages".into(), Value::Array(hydrated_messages));
            if !replayed_tool_envelopes.is_empty() {
                out.insert(
                    "replayed_tool_envelopes".into(),
                    Value::Array(replayed_tool_envelopes),
                );
            }
        }
        if want_turns {
            out.insert("turns".into(), Value::Array(hydrated_turns));
        }
        if want_approvals {
            out.insert("pending_approvals".into(), Value::Array(pending_approvals));
            out.insert("pending_questions".into(), Value::Array(pending_questions));
        }
        Value::Object(out)
    }

    fn translate_session_list_result(&mut self, ctx: &V2RequestCtx, result: &Value) -> Value {
        let mut first_profile: Option<String> = None;
        let rows: Vec<Value> = result
            .get("sessions")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|s| {
                        let (wire_sid, profile_id) = self.upsert_session_meta_from_summary(s);
                        if first_profile.is_none() && !profile_id.is_empty() {
                            first_profile = Some(profile_id.clone());
                        }
                        let row_profile = ctx
                            .profile_id
                            .as_deref()
                            .filter(|p| !p.is_empty())
                            .unwrap_or(&profile_id);
                        let client_sid = self.client_session_id(&wire_sid, Some(row_profile));
                        json!({
                            "id": client_sid,
                            "title": s.get("title").cloned().unwrap_or(Value::Null),
                            "message_count": s.get("message_count").and_then(Value::as_u64).unwrap_or(0),
                            "updated_at": s.get("updated_at").cloned().unwrap_or(Value::Null),
                            "active_turn": false,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut out = Map::new();
        out.insert("sessions".into(), Value::Array(rows));
        if let Some(ws) = ctx.cwd.as_deref().filter(|s| !s.is_empty()) {
            out.insert("workspace_root".into(), Value::String(ws.to_owned()));
            let pid = ctx
                .profile_id
                .clone()
                .or(first_profile)
                .or_else(|| self.last_profile_id.clone())
                .unwrap_or_else(|| "local".to_owned());
            out.insert("profile_id".into(), Value::String(pid));
        }
        Value::Object(out)
    }

    fn translate_llm_list_result(&mut self, ctx: &V2RequestCtx, result: &Value) -> Value {
        let default_model = result
            .get("default_model")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let default_effort = result
            .get("default_effort")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        let routes: Vec<CachedLlmRoute> = result
            .get("routes")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(parse_cached_route).collect())
            .unwrap_or_default();

        if !routes.is_empty() {
            self.llm_routes_cache = routes.clone();
        } else if result.get("routes").is_some() {
            self.llm_routes_cache.clear();
        }

        let profile_id = ctx
            .profile_id
            .clone()
            .or_else(|| routes.first().map(|r| r.profile_id.clone()))
            .or_else(|| self.last_profile_id.clone())
            .unwrap_or_else(|| "local".to_owned());

        let mut models: Vec<Value> = Vec::new();
        let mut any_selected = false;
        for r in &routes {
            let route_models: Vec<String> = if !r.models.is_empty() {
                r.models.clone()
            } else if r.is_default {
                default_model.clone().into_iter().collect()
            } else {
                Vec::new()
            };
            for m in route_models {
                let selected = r.is_default
                    && match default_model.as_deref() {
                        Some(dm) => dm == m,
                        None => !any_selected,
                    };
                if selected {
                    any_selected = true;
                }
                models.push(json!({
                    "model": m,
                    "provider": r.provider,
                    "title": m,
                    "family": r.provider,
                    "route": r.id,
                    "selected": selected,
                    "available": r.has_api_key || !r.base_url.is_empty(),
                }));
            }
        }
        if !any_selected {
            if let Some(first) = models.first_mut().and_then(Value::as_object_mut) {
                first.insert("selected".into(), Value::Bool(true));
            }
        }

        let (primary, fallbacks) = self.build_configured_models(default_effort.as_deref());

        let mut out = Map::new();
        out.insert("profile_id".into(), Value::String(profile_id));
        if let Some(sid) = &ctx.client_session_id {
            out.insert("session_id".into(), Value::String(sid.clone()));
        }
        if let Some(p) = primary {
            out.insert("primary".into(), p);
        }
        out.insert("fallbacks".into(), Value::Array(fallbacks));
        out.insert("models".into(), Value::Array(models));
        Value::Object(out)
    }

    fn build_configured_models(&self, default_effort: Option<&str>) -> (Option<Value>, Vec<Value>) {
        let to_configured = |r: &CachedLlmRoute| {
            let model_id = r.models.first().cloned().unwrap_or_default();
            let mut obj = Map::new();
            obj.insert("family_id".into(), Value::String(r.provider.clone()));
            obj.insert("model_id".into(), Value::String(model_id));
            obj.insert(
                "route".into(),
                json!({
                    "route_id": r.id,
                    "label": r.label,
                    "base_url": r.base_url,
                    "api_key_env": env_var_for_provider(&r.provider),
                    "api_type": r.provider,
                }),
            );
            obj.insert("has_api_key".into(), Value::Bool(r.has_api_key));
            obj.insert("selected".into(), Value::Bool(r.is_default));
            obj.insert(
                "available".into(),
                Value::Bool(r.has_api_key || !r.base_url.is_empty()),
            );
            if let Some(eff) = default_effort {
                obj.insert("reasoning_effort".into(), Value::String(eff.to_owned()));
            }
            Value::Object(obj)
        };

        let primary_idx = self
            .llm_routes_cache
            .iter()
            .position(|r| r.is_default)
            .or_else(|| (!self.llm_routes_cache.is_empty()).then_some(0));

        let mut primary = None;
        let mut fallbacks = Vec::new();
        for (i, r) in self.llm_routes_cache.iter().enumerate() {
            let v = to_configured(r);
            if Some(i) == primary_idx {
                primary = Some(v);
            } else {
                fallbacks.push(v);
            }
        }
        (primary, fallbacks)
    }

    fn upsert_cached_route(&mut self, route: CachedLlmRoute) {
        if route.is_default {
            for r in &mut self.llm_routes_cache {
                r.is_default = false;
            }
        }
        if let Some(existing) = self.llm_routes_cache.iter_mut().find(|r| r.id == route.id) {
            *existing = route;
        } else {
            self.llm_routes_cache.push(route);
        }
    }

    fn find_cached_route(
        &self,
        route_id: Option<&str>,
        provider: Option<&str>,
        base_url: Option<&str>,
        model_id: Option<&str>,
    ) -> Option<CachedLlmRoute> {
        if let Some(rid) = route_id {
            if let Some(r) = self.llm_routes_cache.iter().find(|r| r.id == rid) {
                return Some(r.clone());
            }
        }
        if let (Some(prov), Some(url)) = (provider, base_url) {
            if let Some(r) = self
                .llm_routes_cache
                .iter()
                .find(|r| r.provider == prov && r.base_url == url)
            {
                return Some(r.clone());
            }
        }
        if let (Some(prov), Some(m)) = (provider, model_id) {
            if let Some(r) = self
                .llm_routes_cache
                .iter()
                .find(|r| r.provider == prov && r.models.iter().any(|x| x == m))
            {
                return Some(r.clone());
            }
        }
        if let Some(m) = model_id {
            if let Some(r) = self
                .llm_routes_cache
                .iter()
                .find(|r| r.models.iter().any(|x| x == m))
            {
                return Some(r.clone());
            }
        }
        None
    }

    fn compute_rollback_seq(&self, wire_sid: &str, num_turns: u32) -> (i64, u32) {
        let Some(seqs) = self.session_meta.get(wire_sid).map(|m| &m.user_msg_seqs) else {
            return (0, 0);
        };
        if seqs.is_empty() || num_turns == 0 {
            return (0, 0);
        }
        let n = seqs.len();
        let drop_n = (num_turns as usize).min(n);
        if drop_n >= n {
            (0, n as u32)
        } else {
            let cutoff = seqs[n - drop_n];
            ((cutoff - 1).max(0), drop_n as u32)
        }
    }

    fn translate_question_answers(&self, request_id: &str, raw: Option<&Value>) -> Value {
        let Some(raw) = raw else {
            return json!({});
        };
        let Some(arr) = raw.as_array() else {
            return raw.clone();
        };
        let item_ids = self.question_item_ids.get(request_id);
        let mut obj = Map::new();
        for (idx, ans) in arr.iter().enumerate() {
            let key = item_ids
                .and_then(|ids| ids.get(idx))
                .cloned()
                .unwrap_or_else(|| format!("q{idx}"));
            let mut selected: Vec<String> = ans
                .get("selected_labels")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let free = ans
                .get("free_text")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let value = match (selected.len(), free) {
                (0, Some(f)) => Value::String(f),
                (1, None) => Value::String(selected.remove(0)),
                (0, None) => Value::String(String::new()),
                (_, Some(f)) => {
                    selected.push(f);
                    json!(selected)
                }
                (_, None) => json!(selected),
            };
            obj.insert(key, value);
        }
        Value::Object(obj)
    }

    fn translate_approval_requested(
        &mut self,
        wire_sid: &str,
        client_sid: &str,
        turn_uuid_hint: Option<Uuid>,
        payload: &Value,
    ) -> Value {
        let request_id = str_field(payload, "request_id");
        let approval_uuid = self.bind_interaction(&request_id);
        let turn_uuid = turn_uuid_hint
            .or_else(|| {
                payload
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|t| self.bind_turn(wire_sid, t))
            })
            .unwrap_or_else(Uuid::nil);
        let tool_name = payload
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("tool");
        let summary = payload
            .get("summary")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(tool_name);
        let input = payload.get("input");

        let (approval_kind, typed_details) = build_approval_typed_details(tool_name, input);

        let mut out = Map::new();
        out.insert("session_id".into(), Value::String(client_sid.to_owned()));
        out.insert(
            "approval_id".into(),
            Value::String(approval_uuid.to_string()),
        );
        out.insert("turn_id".into(), Value::String(turn_uuid.to_string()));
        out.insert("tool_name".into(), Value::String(tool_name.to_owned()));
        out.insert(
            "title".into(),
            Value::String(format!("Approve {tool_name}")),
        );
        out.insert("body".into(), Value::String(summary.to_owned()));
        if let Some(kind) = approval_kind {
            out.insert("approval_kind".into(), Value::String(kind.to_owned()));
        }
        if let Some(td) = typed_details {
            out.insert("typed_details".into(), td);
        }
        Value::Object(out)
    }

    fn translate_question_requested(
        &mut self,
        wire_sid: &str,
        client_sid: &str,
        turn_uuid_hint: Option<Uuid>,
        payload: &Value,
    ) -> Value {
        let request_id = str_field(payload, "request_id");
        let question_uuid = self.bind_interaction(&request_id);
        let turn_uuid = turn_uuid_hint
            .or_else(|| {
                payload
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|t| self.bind_turn(wire_sid, t))
            })
            .unwrap_or_else(Uuid::nil);

        let raw_questions = payload
            .get("questions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut item_ids: Vec<String> = Vec::new();
        let mut translated: Vec<Value> = Vec::new();
        let mut prompts: Vec<String> = Vec::new();

        for (idx, q) in raw_questions.iter().enumerate() {
            let id = q
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("q{idx}"));
            item_ids.push(id.clone());
            let q_text = str_field(q, "question");
            if !q_text.is_empty() {
                prompts.push(q_text.clone());
            }
            let options: Vec<Value> = q
                .get("options")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|opt| match opt {
                            Value::String(label) => Some(json!({
                                "label": label,
                                "description": "",
                            })),
                            Value::Object(map) => {
                                let label = map.get("label").and_then(Value::as_str)?;
                                let desc =
                                    map.get("description").and_then(Value::as_str).unwrap_or("");
                                Some(json!({
                                    "label": label,
                                    "description": desc,
                                }))
                            }
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let multi_select = q
                .get("multi_select")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            translated.push(json!({
                "header": truncate_chars(&id, 12),
                "question": q_text,
                "options": options,
                "multi_select": multi_select,
                "allow_free_text": true,
            }));
        }

        if !request_id.is_empty() {
            self.question_item_ids.insert(request_id, item_ids);
        }

        let title = prompts
            .first()
            .cloned()
            .unwrap_or_else(|| "Question".to_owned());
        let body = prompts.join("\n");

        json!({
            "session_id": client_sid,
            "question_id": question_uuid.to_string(),
            "turn_id": turn_uuid.to_string(),
            "title": title,
            "body": body,
            "questions": translated,
        })
    }

    // ---- inbound notification translation ---------------------------------

    /// Translate one Octos 3.0 notification into zero or more 2.x
    /// `(method, params)` notifications ready for `UiNotification::from_method_and_params`.
    pub(crate) fn translate_notification(
        &mut self,
        method: &str,
        params: Value,
    ) -> Vec<(String, Value)> {
        match method {
            // Absorb v2-only / incompatible notifications quietly.
            "progress/updated" | "model/response" | "goal/updated" | "team/grant/revoked"
            | "server/heartbeat" => return Vec::new(),

            // Unwrapped top-level `{ skipped, action }`.
            "protocol/replay_lossy" => {
                let client_sid = params
                    .get("session_id")
                    .and_then(Value::as_str)
                    .map(|wsid| self.client_session_id(wsid, None))
                    .or_else(|| self.last_opened_client_session.clone())
                    .unwrap_or_default();
                let skipped = params
                    .get("skipped")
                    .or_else(|| params.get("dropped_count"))
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                return vec![(
                    "protocol/replay_lossy".to_owned(),
                    json!({
                        "session_id": client_sid,
                        "dropped_count": skipped,
                    }),
                )];
            }

            _ => {}
        }

        // Standard Octos 3.0 EventEnvelope:
        // { session_id, turn_id?, event_seq, event_type, payload }
        let wire_sid = params
            .get("session_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let wire_tid = params
            .get("turn_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let event_seq = params.get("event_seq").and_then(Value::as_u64).unwrap_or(0);
        let payload = params.get("payload").cloned().unwrap_or(Value::Null);

        let client_sid = self.client_session_id(&wire_sid, None);
        let turn_uuid_opt = wire_tid
            .as_deref()
            .map(|wtid| self.bind_turn(&wire_sid, wtid));
        let turn_uuid = turn_uuid_opt.unwrap_or_else(Uuid::nil);

        match method {
            "turn/started" => {
                let meta = self.session_meta.entry(wire_sid.clone()).or_default();
                meta.active_turn_wire_id = wire_tid;
                meta.segment_idx += 1;
                vec![(
                    "turn/started".to_owned(),
                    json!({
                        "session_id": client_sid,
                        "turn_id": turn_uuid.to_string(),
                        "timestamp": Utc::now().to_rfc3339(),
                    }),
                )]
            }

            "message/delta" => {
                let text = payload
                    .get("delta")
                    .or_else(|| payload.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let seg_idx = self
                    .session_meta
                    .entry(wire_sid.clone())
                    .or_default()
                    .segment_idx;
                let seg_id = format!("{turn_uuid}:seg:{seg_idx}");
                vec![self.next_main_envelope(
                    &wire_sid,
                    &client_sid,
                    turn_uuid,
                    event_seq,
                    json!({
                        "type": "assistant_delta",
                        "data": {
                            "text": text,
                            "assistant_segment_id": seg_id,
                        }
                    }),
                )]
            }

            "message/reasoning_delta" => {
                let text = payload
                    .get("delta")
                    .or_else(|| payload.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                vec![self.next_main_envelope(
                    &wire_sid,
                    &client_sid,
                    turn_uuid,
                    event_seq,
                    json!({
                        "type": "reasoning_delta",
                        "data": { "text": text }
                    }),
                )]
            }

            "tool/started" => {
                let tool_call_id = str_field(&payload, "tool_call_id");
                let name = payload
                    .get("name")
                    .or_else(|| payload.get("tool_name"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let args_preview = payload
                    .get("arguments")
                    .filter(|v| !v.is_null())
                    .map(|v| truncate_chars(&v.to_string(), 700));
                self.session_meta
                    .entry(wire_sid.clone())
                    .or_default()
                    .segment_idx += 1;
                vec![self.next_main_envelope(
                    &wire_sid,
                    &client_sid,
                    turn_uuid,
                    event_seq,
                    json!({
                        "type": "tool_start",
                        "data": {
                            "tool_call_id": tool_call_id,
                            "name": name,
                            "arguments_preview": args_preview,
                        }
                    }),
                )]
            }

            "tool/progress" => {
                let tool_call_id = str_field(&payload, "tool_call_id");
                let message = payload
                    .get("output")
                    .or_else(|| payload.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                vec![self.next_main_envelope(
                    &wire_sid,
                    &client_sid,
                    turn_uuid,
                    event_seq,
                    json!({
                        "type": "tool_progress",
                        "data": {
                            "tool_call_id": tool_call_id,
                            "message": message,
                        }
                    }),
                )]
            }

            "tool/completed" => {
                let tool_call_id = str_field(&payload, "tool_call_id");
                let is_error = payload
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let output_preview = payload
                    .get("output")
                    .and_then(Value::as_str)
                    .map(|s| truncate_chars(s, 2048));
                self.session_meta
                    .entry(wire_sid.clone())
                    .or_default()
                    .segment_idx += 1;
                let mut data = Map::new();
                data.insert("tool_call_id".into(), Value::String(tool_call_id));
                data.insert(
                    "status".into(),
                    Value::String(if is_error { "error" } else { "complete" }.to_owned()),
                );
                if is_error {
                    if let Some(err) = &output_preview {
                        data.insert("error".into(), Value::String(err.clone()));
                    }
                }
                if let Some(prev) = output_preview {
                    data.insert("output_preview".into(), Value::String(prev));
                }
                vec![self.next_main_envelope(
                    &wire_sid,
                    &client_sid,
                    turn_uuid,
                    event_seq,
                    json!({
                        "type": "tool_end",
                        "data": Value::Object(data),
                    }),
                )]
            }

            "file/attached" => {
                let path = payload
                    .get("handle")
                    .or_else(|| payload.get("path"))
                    .or_else(|| payload.get("filename"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mime = payload
                    .get("mime_type")
                    .or_else(|| payload.get("mime"))
                    .and_then(Value::as_str)
                    .unwrap_or("application/octet-stream");
                let size_bytes = payload
                    .get("size_bytes")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let seg_idx = self
                    .session_meta
                    .entry(wire_sid.clone())
                    .or_default()
                    .segment_idx;
                let seg_id = format!("{turn_uuid}:seg:{seg_idx}");
                vec![self.next_main_envelope(
                    &wire_sid,
                    &client_sid,
                    turn_uuid,
                    event_seq,
                    json!({
                        "type": "file_attached",
                        "data": {
                            "path": path,
                            "mime": mime,
                            "size_bytes": size_bytes,
                            "attachment_owner": {
                                "assistant_segment_id": seg_id,
                            }
                        }
                    }),
                )]
            }

            "turn/completed" => {
                if let Some(meta) = self.session_meta.get_mut(&wire_sid) {
                    if meta.active_turn_wire_id == wire_tid {
                        meta.active_turn_wire_id = None;
                    }
                }
                let mut data = Map::new();
                data.insert("outcome".into(), Value::String("completed".to_owned()));
                if let Some(u) = translate_token_usage(payload.get("usage")) {
                    data.insert("token_usage".into(), u);
                }
                vec![self.next_main_envelope(
                    &wire_sid,
                    &client_sid,
                    turn_uuid,
                    event_seq,
                    json!({
                        "type": "turn_terminal",
                        "data": Value::Object(data),
                    }),
                )]
            }

            "turn/error" => {
                if let Some(meta) = self.session_meta.get_mut(&wire_sid) {
                    if meta.active_turn_wire_id == wire_tid {
                        meta.active_turn_wire_id = None;
                    }
                }
                let message = payload
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("turn error");
                let mut data = Map::new();
                data.insert("outcome".into(), Value::String("errored".to_owned()));
                data.insert(
                    "error".into(),
                    json!({
                        "code": "turn_error",
                        "message": message,
                    }),
                );
                if let Some(u) = translate_token_usage(payload.get("usage")) {
                    data.insert("token_usage".into(), u);
                }
                vec![self.next_main_envelope(
                    &wire_sid,
                    &client_sid,
                    turn_uuid,
                    event_seq,
                    json!({
                        "type": "turn_terminal",
                        "data": Value::Object(data),
                    }),
                )]
            }

            "approval/requested" => {
                let evt = self.translate_approval_requested(
                    &wire_sid,
                    &client_sid,
                    turn_uuid_opt,
                    &payload,
                );
                vec![("approval/requested".to_owned(), evt)]
            }

            "approval/decided" => {
                let request_id = str_field(&payload, "request_id");
                let approval_uuid = self.bind_interaction(&request_id);
                let raw_dec = str_field(&payload, "decision");
                let (decision, scope) = match raw_dec.as_str() {
                    "deny" => ("deny", None),
                    "allow_session" => ("approve", Some("session")),
                    _ => ("approve", Some("request")),
                };
                let mut out = Map::new();
                out.insert("session_id".into(), Value::String(client_sid));
                out.insert(
                    "approval_id".into(),
                    Value::String(approval_uuid.to_string()),
                );
                out.insert("turn_id".into(), Value::String(turn_uuid.to_string()));
                out.insert("decision".into(), Value::String(decision.to_owned()));
                if let Some(sc) = scope {
                    out.insert("scope".into(), Value::String(sc.to_owned()));
                }
                out.insert("decided_at".into(), Value::String(Utc::now().to_rfc3339()));
                out.insert("decided_by".into(), Value::String("user".to_owned()));
                out.insert("auto_resolved".into(), Value::Bool(false));
                vec![("approval/decided".to_owned(), Value::Object(out))]
            }

            "approval/auto_resolved" => {
                let request_id = str_field(&payload, "request_id");
                let approval_uuid = self.bind_interaction(&request_id);
                let scope_match = payload
                    .get("scope")
                    .and_then(Value::as_str)
                    .unwrap_or("session");
                vec![(
                    "approval/auto_resolved".to_owned(),
                    json!({
                        "session_id": client_sid,
                        "approval_id": approval_uuid.to_string(),
                        "turn_id": turn_uuid.to_string(),
                        "tool_name": scope_match,
                        "scope": "session",
                        "scope_match": scope_match,
                        "decision": "approve",
                    }),
                )]
            }

            "approval/cancelled" => {
                let request_id = str_field(&payload, "request_id");
                let approval_uuid = self.bind_interaction(&request_id);
                vec![(
                    "approval/cancelled".to_owned(),
                    json!({
                        "session_id": client_sid,
                        "approval_id": approval_uuid.to_string(),
                        "turn_id": turn_uuid.to_string(),
                        "reason": "turn_interrupted",
                    }),
                )]
            }

            "user_question/requested" => {
                let evt = self.translate_question_requested(
                    &wire_sid,
                    &client_sid,
                    turn_uuid_opt,
                    &payload,
                );
                vec![("user_question/requested".to_owned(), evt)]
            }

            "user_question/answered" => {
                let request_id = str_field(&payload, "request_id");
                let question_uuid = self.bind_interaction(&request_id);
                vec![(
                    "user_question/cancelled".to_owned(),
                    json!({
                        "session_id": client_sid,
                        "question_id": question_uuid.to_string(),
                        "turn_id": turn_uuid.to_string(),
                        "reason": "answered",
                    }),
                )]
            }

            "user_question/cancelled" => {
                let request_id = str_field(&payload, "request_id");
                let question_uuid = self.bind_interaction(&request_id);
                vec![(
                    "user_question/cancelled".to_owned(),
                    json!({
                        "session_id": client_sid,
                        "question_id": question_uuid.to_string(),
                        "turn_id": turn_uuid.to_string(),
                        "reason": "turn_interrupted",
                    }),
                )]
            }

            "plan/updated" => {
                let items: Vec<Value> = payload
                    .get("steps")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .enumerate()
                            .map(|(idx, step)| {
                                let id = step
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.is_empty())
                                    .map(ToOwned::to_owned)
                                    .unwrap_or_else(|| format!("step-{idx}"));
                                let title = str_field(step, "title");
                                let status = match step.get("status").and_then(Value::as_str) {
                                    Some("in_progress") => "in_progress",
                                    Some("completed") => "completed",
                                    // Coerce "failed" or unknown safely to "pending".
                                    _ => "pending",
                                };
                                json!({
                                    "id": id,
                                    "title": title,
                                    "status": status,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let mut out = Map::new();
                out.insert("session_id".into(), Value::String(client_sid));
                if let Some(u) = turn_uuid_opt {
                    out.insert("turn_id".into(), Value::String(u.to_string()));
                }
                out.insert(
                    "plan".into(),
                    json!({
                        "items": items,
                        "updated_at_ms": Utc::now().timestamp_millis(),
                    }),
                );
                vec![("plan/updated".to_owned(), Value::Object(out))]
            }

            "warning" => {
                let message = payload.get("message").and_then(Value::as_str).unwrap_or("");
                let mut out = Map::new();
                out.insert("session_id".into(), Value::String(client_sid));
                if let Some(u) = turn_uuid_opt {
                    out.insert("turn_id".into(), Value::String(u.to_string()));
                }
                out.insert("code".into(), Value::String("warning".to_owned()));
                out.insert("message".into(), Value::String(message.to_owned()));
                vec![("warning".to_owned(), Value::Object(out))]
            }

            _ => vec![(method.to_owned(), params)],
        }
    }
}

// ---------------------------------------------------------------------------
// Detection & error helpers
// ---------------------------------------------------------------------------

/// Does a `config/capabilities/list` response advertise OUP v2?
pub(crate) fn is_v2_capabilities_reply(result: &Value) -> bool {
    let caps = result.get("capabilities").unwrap_or(result);
    caps.get("protocol").and_then(Value::as_str) == Some(OUP_V2_PROTOCOL)
        || caps.pointer("/version/protocol").and_then(Value::as_str) == Some(OUP_V2_PROTOCOL)
}

/// Does a `session/open` response carry the OUP v2 `{ session, created }` shape
/// rather than the 2.x `{ opened: ... }` shape?
pub(crate) fn is_v2_session_open_reply(result: &Value) -> bool {
    result.get("opened").is_none()
        && result
            .get("session")
            .and_then(|s| s.get("session_id"))
            .and_then(Value::as_str)
            .is_some()
}

/// Does a `server/instance.get` response advertise OUP v2?
pub(crate) fn is_v2_server_instance_reply(result: &Value) -> bool {
    result.get("protocol").and_then(Value::as_str) == Some(OUP_V2_PROTOCOL)
}

/// Does a JSON-RPC error from Octos 3.0 signal expired/revoked WS authentication?
pub(crate) fn is_v2_auth_expired_error(err: &RpcError) -> bool {
    if err.code != -32003 {
        return false;
    }
    let lower = err.message.to_ascii_lowercase();
    lower.contains("expired")
        || lower.contains("revoked")
        || lower.contains("missing authentication token")
        || lower.contains("solo user no longer exists")
}

// ---------------------------------------------------------------------------
// Pure translation helpers
// ---------------------------------------------------------------------------

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_owned()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}...")
    } else {
        taken
    }
}

fn join_posix_path(parent: &str, name: &str) -> String {
    let p = parent.trim_end_matches('/');
    let n = name.trim_start_matches('/');
    if p.is_empty() {
        format!("/{n}")
    } else {
        format!("{p}/{n}")
    }
}

fn normalize_reasoning_effort(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "max" => Some("max"),
        _ => None,
    }
}

fn permission_selection_json(v2_profile: &str) -> Value {
    match v2_profile.trim().to_ascii_lowercase().as_str() {
        "read_only" | "read-only" | "readonly" => json!({
            "mode": "read_only",
            "network": "deny",
        }),
        "full" | "full_access" | "danger_full_access" => json!({
            "mode": "danger_full_access",
            "network": "allow",
        }),
        _ => json!({
            "mode": "workspace_write",
            "network": "deny",
        }),
    }
}

fn translate_token_usage(raw: Option<&Value>) -> Option<Value> {
    let obj = raw?.as_object()?;
    let input = obj.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let output = obj
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reasoning = obj
        .get("reasoning_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read = obj
        .get("cache_read_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_write = obj
        .get("cache_write_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Some(json!({
        "input_tokens": input,
        "output_tokens": output,
        "reasoning_tokens": reasoning,
        "cache_read_tokens": cache_read,
        "cache_write_tokens": cache_write,
    }))
}

fn build_approval_typed_details(
    tool_name: &str,
    input: Option<&Value>,
) -> (Option<&'static str>, Option<Value>) {
    let Some(obj) = input.and_then(Value::as_object) else {
        return (None, None);
    };
    let cmd_line = obj
        .get("command")
        .or_else(|| obj.get("cmd"))
        .or_else(|| obj.get("command_line"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let argv: Vec<String> = obj
        .get("argv")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if cmd_line.is_some() || !argv.is_empty() {
        let mut command = Map::new();
        if let Some(line) = cmd_line {
            command.insert("command_line".into(), Value::String(line.to_owned()));
        }
        if !argv.is_empty() {
            command.insert("argv".into(), json!(argv));
        }
        if let Some(cwd) = obj.get("cwd").and_then(Value::as_str) {
            command.insert("cwd".into(), Value::String(cwd.to_owned()));
        }
        return (
            Some("command"),
            Some(json!({
                "kind": "command",
                "command": Value::Object(command),
            })),
        );
    }

    if let Some(path) = obj
        .get("path")
        .or_else(|| obj.get("file_path"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return (
            Some("filesystem"),
            Some(json!({
                "kind": "filesystem",
                "filesystem": {
                    "operation": tool_name,
                    "paths": [path],
                    "outside_workspace": false,
                }
            })),
        );
    }

    (None, None)
}

fn env_var_for_provider(provider: &str) -> String {
    match provider.trim().to_ascii_lowercase().as_str() {
        "openai" | "openai-responses" => "OPENAI_API_KEY".to_owned(),
        "anthropic" => "ANTHROPIC_API_KEY".to_owned(),
        "gemini" | "google" => "GEMINI_API_KEY".to_owned(),
        "deepseek" => "DEEPSEEK_API_KEY".to_owned(),
        "openrouter" => "OPENROUTER_API_KEY".to_owned(),
        "kimi" | "moonshot" => "MOONSHOT_API_KEY".to_owned(),
        "glm" | "zhipu" | "zai" => "ZAI_API_KEY".to_owned(),
        other => {
            let clean: String = other
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_uppercase()
                    } else {
                        '_'
                    }
                })
                .collect();
            format!("{clean}_API_KEY")
        }
    }
}

fn translate_llm_catalog(result: &Value) -> Value {
    let mut families = BTreeMap::new();
    if let Some(providers) = result.get("providers").and_then(Value::as_array) {
        for item in providers {
            let Some(provider) = item.get("provider").and_then(Value::as_str) else {
                continue;
            };
            let display_name = item
                .get("display_name")
                .and_then(Value::as_str)
                .unwrap_or(provider);
            let default_base_url = item
                .get("default_base_url")
                .and_then(Value::as_str)
                .unwrap_or("");
            let env = env_var_for_provider(provider);
            let endpoint = json!({
                "id": "default",
                "label": display_name,
                "base_url": default_base_url,
                "api_key_env": env,
                "api_type": provider,
            });
            let models: Vec<Value> = item
                .get("default_models")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|m| {
                            json!({
                                "id": m,
                                "endpoints": [endpoint.clone()],
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            families.insert(
                provider.to_owned(),
                json!({
                    "env": env,
                    "models": models,
                }),
            );
        }
    }
    json!({ "families": families })
}

fn parse_cached_route(v: &Value) -> Option<CachedLlmRoute> {
    let id = v.get("id")?.as_str()?.to_owned();
    Some(CachedLlmRoute {
        id,
        profile_id: str_field(v, "profile_id"),
        provider: str_field(v, "provider"),
        label: str_field(v, "label"),
        base_url: str_field(v, "base_url"),
        has_api_key: v
            .get("has_api_key")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        models: v
            .get("models")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        is_default: v
            .get("is_default")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn translate_mcp_status_list(
    ctx: &V2RequestCtx,
    result: &Value,
    fallback_profile: Option<&str>,
) -> Value {
    let client_sid = ctx.client_session_id.clone().unwrap_or_default();
    let profile_id = ctx
        .profile_id
        .clone()
        .or_else(|| fallback_profile.map(ToOwned::to_owned))
        .unwrap_or_else(|| "local".to_owned());

    let mut servers = Vec::new();
    let mut connected: u64 = 0;
    let mut failed: u64 = 0;
    let mut disabled: u64 = 0;

    if let Some(connectors) = result.get("connectors").and_then(Value::as_array) {
        for c in connectors {
            let conn = c.get("connector").unwrap_or(c);
            let id = str_field(conn, "id");
            if id.is_empty() {
                continue;
            }
            let display_name = conn
                .get("name")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let transport = conn
                .pointer("/transport/type")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let raw_state = c
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("disconnected");
            let status = match raw_state {
                "connected" => {
                    connected += 1;
                    "connected"
                }
                "disabled" => {
                    disabled += 1;
                    "disabled"
                }
                "error" | "failed" => {
                    failed += 1;
                    "failed"
                }
                other => other,
            };
            let tool_names: Vec<String> = c
                .get("tools")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|t| {
                            t.get("name").and_then(Value::as_str).map(ToOwned::to_owned)
                        })
                        .collect()
                })
                .unwrap_or_default();
            servers.push(json!({
                "id": id,
                "display_name": display_name,
                "transport": transport,
                "status": status,
                "tool_count": tool_names.len(),
                "tools": tool_names,
                "error": c.get("error").cloned().unwrap_or(Value::Null),
            }));
        }
    }

    json!({
        "session_id": client_sid,
        "profile_id": profile_id,
        "servers": servers,
        "summary": {
            "connected": connected,
            "connecting": 0,
            "failed": failed,
            "disabled": disabled,
        }
    })
}

fn translate_tool_status_list(
    ctx: &V2RequestCtx,
    result: &Value,
    fallback_profile: Option<&str>,
) -> Value {
    let client_sid = ctx.client_session_id.clone().unwrap_or_default();
    let profile_id = ctx
        .profile_id
        .clone()
        .or_else(|| fallback_profile.map(ToOwned::to_owned))
        .unwrap_or_else(|| "local".to_owned());

    let mut seen = HashSet::new();
    let mut tools = Vec::new();
    if let Some(arr) = result.get("tools").and_then(Value::as_array) {
        for item in arr {
            let Some(name) = item
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if !seen.insert(name.to_owned()) {
                continue;
            }
            let source = item
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("builtin");
            let category = if source.starts_with("mcp:") {
                "mcp"
            } else {
                "builtin"
            };
            let enabled = item.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let mut row = Map::new();
            row.insert("name".into(), Value::String(name.to_owned()));
            row.insert("category".into(), Value::String(category.to_owned()));
            row.insert(
                "status".into(),
                Value::String(if enabled { "enabled" } else { "disabled" }.to_owned()),
            );
            row.insert(
                "policy".into(),
                Value::String(if enabled { "allow" } else { "deny" }.to_owned()),
            );
            row.insert("aliases".into(), json!([]));
            if let Some(desc) = item.get("description").and_then(Value::as_str) {
                row.insert("detail".into(), Value::String(desc.to_owned()));
            }
            tools.push(Value::Object(row));
        }
    }

    json!({
        "session_id": client_sid,
        "profile_id": profile_id,
        "policy_id": "default",
        "tools": tools,
    })
}

/// Parse a unified `git diff --no-color` string into 2.x [`DiffPreviewFile`]s.
pub(crate) fn parse_unified_diff(diff: &str, files_changed: &[String]) -> Vec<DiffPreviewFile> {
    let mut files: Vec<DiffPreviewFile> = Vec::new();
    let mut current: Option<DiffPreviewFile> = None;
    let mut current_hunk: Option<DiffPreviewHunk> = None;
    let mut old_line: u32 = 0;
    let mut new_line: u32 = 0;

    let flush_hunk = |file: &mut Option<DiffPreviewFile>, hunk: &mut Option<DiffPreviewHunk>| {
        if let (Some(f), Some(h)) = (file.as_mut(), hunk.take()) {
            f.hunks.push(h);
        }
    };

    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush_hunk(&mut current, &mut current_hunk);
            if let Some(f) = current.take() {
                files.push(f);
            }
            let (old_p, new_p) = parse_diff_git_paths(rest);
            current = Some(DiffPreviewFile {
                path: new_p,
                old_path: None,
                status: DiffPreviewFileStatus::Modified,
                hunks: Vec::new(),
            });
            if !old_p.is_empty() {
                if let Some(f) = current.as_mut() {
                    if f.path.is_empty() {
                        f.path = old_p;
                    }
                }
            }
            continue;
        }

        let Some(file) = current.as_mut() else {
            continue;
        };

        if current_hunk.is_none() {
            if line.starts_with("new file mode ") {
                file.status = DiffPreviewFileStatus::Added;
                continue;
            }
            if line.starts_with("deleted file mode ") {
                file.status = DiffPreviewFileStatus::Deleted;
                continue;
            }
            if let Some(from) = line.strip_prefix("rename from ") {
                file.status = DiffPreviewFileStatus::Renamed;
                file.old_path = Some(from.trim().to_owned());
                continue;
            }
            if let Some(to) = line.strip_prefix("rename to ") {
                file.status = DiffPreviewFileStatus::Renamed;
                file.path = to.trim().to_owned();
                continue;
            }
            if let Some(p) = line.strip_prefix("--- ") {
                if p.trim() == "/dev/null" {
                    file.status = DiffPreviewFileStatus::Added;
                } else if file.status == DiffPreviewFileStatus::Deleted {
                    file.path = strip_ab_prefix(p.trim()).to_owned();
                }
                continue;
            }
            if let Some(p) = line.strip_prefix("+++ ") {
                if p.trim() == "/dev/null" {
                    file.status = DiffPreviewFileStatus::Deleted;
                } else {
                    file.path = strip_ab_prefix(p.trim()).to_owned();
                }
                continue;
            }
        }

        if line.starts_with("@@ ") {
            flush_hunk(&mut current, &mut current_hunk);
            let (o, n) = parse_hunk_starts(line);
            old_line = o;
            new_line = n;
            current_hunk = Some(DiffPreviewHunk {
                header: line.to_owned(),
                lines: Vec::new(),
            });
            continue;
        }

        if let Some(hunk) = current_hunk.as_mut() {
            if line.starts_with("\\ No newline at end of file") {
                continue;
            }
            if let Some(rest) = line.strip_prefix('+') {
                hunk.lines.push(DiffPreviewLine {
                    kind: DiffPreviewLineKind::Added,
                    content: rest.to_owned(),
                    old_line: None,
                    new_line: Some(new_line),
                });
                new_line = new_line.saturating_add(1);
            } else if let Some(rest) = line.strip_prefix('-') {
                hunk.lines.push(DiffPreviewLine {
                    kind: DiffPreviewLineKind::Removed,
                    content: rest.to_owned(),
                    old_line: Some(old_line),
                    new_line: None,
                });
                old_line = old_line.saturating_add(1);
            } else {
                let content = line.strip_prefix(' ').unwrap_or(line);
                hunk.lines.push(DiffPreviewLine {
                    kind: DiffPreviewLineKind::Context,
                    content: content.to_owned(),
                    old_line: Some(old_line),
                    new_line: Some(new_line),
                });
                old_line = old_line.saturating_add(1);
                new_line = new_line.saturating_add(1);
            }
        }
    }

    flush_hunk(&mut current, &mut current_hunk);
    if let Some(f) = current.take() {
        files.push(f);
    }

    if files.is_empty() && !files_changed.is_empty() {
        for p in files_changed {
            files.push(DiffPreviewFile {
                path: p.clone(),
                old_path: None,
                status: DiffPreviewFileStatus::Modified,
                hunks: Vec::new(),
            });
        }
    }

    files
}

fn strip_ab_prefix(p: &str) -> &str {
    p.strip_prefix("a/")
        .or_else(|| p.strip_prefix("b/"))
        .unwrap_or(p)
}

fn parse_diff_git_paths(rest: &str) -> (String, String) {
    let mut parts = rest.splitn(2, " b/");
    let first = parts.next().unwrap_or("").trim();
    let second = parts.next().unwrap_or("").trim();
    let old_p = strip_ab_prefix(first).to_owned();
    let new_p = if second.is_empty() {
        old_p.clone()
    } else {
        second.to_owned()
    };
    (old_p, new_p)
}

fn parse_hunk_starts(header: &str) -> (u32, u32) {
    let mut old_start = 1u32;
    let mut new_start = 1u32;
    for tok in header.split_whitespace() {
        if let Some(rest) = tok.strip_prefix('-') {
            if let Some(n) = rest.split(',').next().and_then(|s| s.parse::<u32>().ok()) {
                old_start = n;
            }
        } else if let Some(rest) = tok.strip_prefix('+') {
            if let Some(n) = rest.split(',').next().and_then(|s| s.parse::<u32>().ok()) {
                new_start = n;
            }
        }
    }
    (old_start, new_start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use octos_ui_protocol::ui_protocol::{
        ApprovalRespondResult, PermissionProfileListResult, PermissionProfileSetResult,
        ProfileLocalCreateResult, SessionForkResult, SessionHydrateResult, SessionOpenResult,
        TurnInterruptResult, TurnStartResult, TurnStateGetResult, UiNotification,
        UserQuestionRespondResult,
    };

    #[test]
    fn capabilities_translation_satisfies_coding_session_requirements_and_aliases_skills() {
        let mut st = V2State::new();
        let raw = json!({
            "capabilities": {
                "protocol": "octos-ui/v2",
                "schema_version": 2,
                "version": { "protocol": "octos-ui/v2", "schema_version": 2, "jsonrpc": "2.0" },
                "capabilities_schema_version": 2,
                "supported_methods": [
                    "session/open", "session/hydrate", "turn/start",
                    "permission/profile/list", "profile/local/create",
                    "skill/list", "skill/install", "skill/remove"
                ],
                "supported_notifications": ["turn/started", "message/delta"],
                "supported_features": ["state.session_hydrate.v1", "user_question.v1"]
            }
        });
        assert!(is_v2_capabilities_reply(&raw));
        let out = st.translate_and_cache_capabilities(&raw);
        let caps = &out["capabilities"];
        let methods: Vec<&str> = caps["supported_methods"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let features: Vec<&str> = caps["supported_features"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let notifs: Vec<&str> = caps["supported_notifications"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();

        assert!(features.contains(&"projection.envelope.v2"));
        assert!(features.contains(&"state.session_hydrate.v1"));
        assert!(features.contains(&"auxiliary.rest_to_ws.v1"));
        assert!(features.contains(&"permission.profile.v1"));
        assert!(methods.contains(&"profile/skills/list"));
        assert!(methods.contains(&"profile/skills/install"));
        assert!(methods.contains(&"profile/skills/remove"));
        assert!(notifs.contains(&"projection/envelope"));
    }

    #[test]
    fn session_open_translates_cwd_and_embeds_capabilities() {
        let mut st = V2State::new();
        st.translate_and_cache_capabilities(&json!({
            "capabilities": {
                "protocol": "octos-ui/v2",
                "supported_methods": ["session/open", "session/hydrate", "turn/start"],
                "supported_notifications": [],
                "supported_features": ["state.session_hydrate.v1"]
            }
        }));
        let (method, wire_params, ctx) = st.translate_request(
            "session/open",
            &json!({
                "session_id": "local:api:chat-1",
                "profile_id": "local",
                "cwd": "/tmp/ws"
            }),
        );
        assert_eq!(method, "session/open");
        assert_eq!(wire_params["workspace_root"], "/tmp/ws");
        assert!(wire_params.get("cwd").is_none());

        let v2_reply = json!({
            "session": {
                "session_id": "local:api:chat-1",
                "owner_user_id": "local",
                "profile_id": "local",
                "workspace_root": "/tmp/ws",
                "title": "New Session",
                "permission_profile": "sandbox",
                "effort": "high",
                "message_count": 0,
                "created_at": "2026-12-20T00:00:00Z",
                "updated_at": "2026-12-20T00:00:00Z"
            },
            "created": true
        });
        assert!(is_v2_session_open_reply(&v2_reply));
        let translated = st.translate_response(&ctx, v2_reply);
        let decoded: SessionOpenResult =
            serde_json::from_value(translated).expect("decodes as 2.x SessionOpenResult");
        assert_eq!(decoded.opened.session_id.0, "local:api:chat-1");
        assert_eq!(decoded.opened.active_profile_id.as_deref(), Some("local"));
        assert_eq!(decoded.opened.workspace_root.as_deref(), Some("/tmp/ws"));
        assert_eq!(decoded.created, Some(true));
        assert!(decoded
            .opened
            .capabilities
            .supported_features
            .iter()
            .any(|f| f == "projection.envelope.v2"));
    }

    #[test]
    fn session_list_aliases_bare_ses_ids_and_echoes_scope() {
        let mut st = V2State::new();
        let (_, wire_params, ctx) = st.translate_request(
            "session/list",
            &json!({ "cwd": "/tmp/proj", "profile_id": "local" }),
        );
        assert_eq!(wire_params["workspace_root"], "/tmp/proj");

        let translated = st.translate_response(
            &ctx,
            json!({
                "sessions": [
                    {
                        "session_id": "ses_0192abc",
                        "owner_user_id": "local",
                        "profile_id": "local",
                        "workspace_root": "/tmp/proj",
                        "title": "Pre-existing web session",
                        "permission_profile": "sandbox",
                        "message_count": 4,
                        "created_at": "2026-12-20T00:00:00Z",
                        "updated_at": "2026-12-20T01:00:00Z"
                    }
                ]
            }),
        );
        assert_eq!(translated["workspace_root"], "/tmp/proj");
        assert_eq!(translated["profile_id"], "local");
        assert_eq!(translated["sessions"][0]["id"], "local:api:ses_0192abc");
        // Reverse lookup recovers the bare wire session_id.
        assert_eq!(st.wire_session_id("local:api:ses_0192abc"), "ses_0192abc");
    }

    #[test]
    fn session_hydrate_synthesizes_tool_envelopes_and_tracks_user_seqs_for_rollback() {
        let mut st = V2State::new();
        let (_, wire_params, ctx) = st.translate_request(
            "session/hydrate",
            &json!({
                "session_id": "local:api:s1",
                "include": ["messages", "turns", "pending_approvals"]
            }),
        );
        assert_eq!(wire_params["session_id"], "local:api:s1");

        let translated = st.translate_response(
            &ctx,
            json!({
                "session": {
                    "session_id": "local:api:s1",
                    "owner_user_id": "local",
                    "profile_id": "local",
                    "workspace_root": "/tmp/ws",
                    "title": "Test",
                    "permission_profile": "sandbox",
                    "message_count": 4,
                    "created_at": "2026-12-20T00:00:00Z",
                    "updated_at": "2026-12-20T00:00:00Z"
                },
                "messages": [
                    {
                        "id": "m1", "session_id": "local:api:s1", "seq": 1, "turn_id": "trn_1",
                        "role": "user", "content": "turn 1", "created_at": "2026-12-20T00:00:01Z"
                    },
                    {
                        "id": "m2", "session_id": "local:api:s1", "seq": 2, "turn_id": "trn_1",
                        "role": "assistant", "content": "done", "reasoning": "thinking",
                        "tool_calls": [{ "tool_call_id": "tc1", "name": "shell", "arguments": {"cmd": "ls"}, "output": "ok", "is_error": false }],
                        "created_at": "2026-12-20T00:00:02Z"
                    },
                    {
                        "id": "m3", "session_id": "local:api:s1", "seq": 3, "turn_id": "trn_2",
                        "role": "user", "content": "turn 2", "created_at": "2026-12-20T00:00:03Z"
                    },
                    {
                        "id": "m4", "session_id": "local:api:s1", "seq": 4, "turn_id": "trn_2",
                        "role": "assistant", "content": "reply 2", "created_at": "2026-12-20T00:00:04Z"
                    }
                ],
                "turn_state": {
                    "session_id": "local:api:s1",
                    "running": false,
                    "pending_approvals": [],
                    "pending_questions": []
                },
                "approval_scopes": []
            }),
        );
        let decoded: SessionHydrateResult =
            serde_json::from_value(translated).expect("decodes as 2.x SessionHydrateResult");
        assert_eq!(decoded.messages.as_ref().unwrap().len(), 4);
        assert_eq!(decoded.replayed_tool_envelopes.as_ref().unwrap().len(), 2);

        // Rollback 1 turn drops seq >= 3 -> to_seq = 2.
        let (_, rb_params, rb_ctx) = st.translate_request(
            "session/rollback",
            &json!({ "session_id": "local:api:s1", "num_turns": 1 }),
        );
        assert_eq!(rb_params["to_seq"], 2);
        assert_eq!(rb_ctx.dropped_turns, 1);
    }

    #[test]
    fn turn_start_early_event_race_binds_same_client_uuid() {
        let mut st = V2State::new();
        let client_turn = Uuid::new_v4();
        let (_, wire_params, ctx) = st.translate_request(
            "turn/start",
            &json!({
                "session_id": "local:api:s1",
                "turn_id": client_turn.to_string(),
                "input": [{ "kind": "text", "text": "hello" }],
                "media": [{ "path": "up/abc/pic.png", "mime": "image/png", "size_bytes": 123 }],
                "reasoning_effort": "high"
            }),
        );
        assert_eq!(wire_params["input"], "hello");
        assert_eq!(wire_params["effort"], "high");
        assert_eq!(wire_params["media"][0]["handle"], "up/abc/pic.png");
        assert_eq!(wire_params["media"][0]["filename"], "pic.png");
        assert_eq!(wire_params["media"][0]["mime_type"], "image/png");

        // Early `turn/started` arrives BEFORE `turn/start` reply!
        let notifs = st.translate_notification(
            "turn/started",
            json!({
                "session_id": "local:api:s1",
                "turn_id": "trn_early",
                "event_seq": 1,
                "event_type": "turn/started",
                "payload": {}
            }),
        );
        assert_eq!(notifs.len(), 1);
        let parsed = UiNotification::from_method_and_params(&notifs[0].0, notifs[0].1.clone())
            .expect("decodes TurnStarted");
        match parsed {
            UiNotification::TurnStarted(e) => assert_eq!(e.turn_id.0, client_turn),
            other => panic!("unexpected: {other:?}"),
        }

        // Now `turn/start` reply arrives and binds idempotently.
        let reply = st.translate_response(
            &ctx,
            json!({ "session_id": "local:api:s1", "turn_id": "trn_early" }),
        );
        let decoded: TurnStartResult = serde_json::from_value(reply).unwrap();
        assert!(decoded.accepted);
        assert_eq!(
            st.wire_turn_id(&client_turn.to_string()).as_deref(),
            Some("trn_early")
        );
    }

    #[test]
    fn streaming_notifications_produce_monotonic_v2_envelopes_with_segment_bumps() {
        let mut st = V2State::new();
        let client_turn = Uuid::new_v4();
        st.queue_turn_start("local:api:s1", client_turn);
        st.bind_turn("local:api:s1", "trn_stream");

        let events = [
            ("message/reasoning_delta", json!({ "delta": "thinking..." })),
            ("message/delta", json!({ "delta": "step 1" })),
            (
                "tool/started",
                json!({ "tool_call_id": "tc1", "name": "shell", "arguments": {"cmd": "pwd"} }),
            ),
            (
                "tool/progress",
                json!({ "tool_call_id": "tc1", "output": "running" }),
            ),
            (
                "tool/completed",
                json!({ "tool_call_id": "tc1", "name": "shell", "output": "/tmp", "is_error": false }),
            ),
            (
                "file/attached",
                json!({ "handle": "up/a/out.txt", "filename": "out.txt", "mime_type": "text/plain" }),
            ),
            ("message/delta", json!({ "delta": "done!" })),
            (
                "turn/completed",
                json!({ "usage": { "input_tokens": 10, "output_tokens": 20 } }),
            ),
        ];

        let mut seqs = Vec::new();
        let mut seg_ids = Vec::new();
        for (i, (ev_type, payload)) in events.iter().enumerate() {
            let out = st.translate_notification(
                ev_type,
                json!({
                    "session_id": "local:api:s1",
                    "turn_id": "trn_stream",
                    "event_seq": (i + 1) as u64,
                    "event_type": ev_type,
                    "payload": payload
                }),
            );
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].0, "projection/envelope");
            let notif = UiNotification::from_method_and_params(&out[0].0, out[0].1.clone())
                .expect("decodes EnvelopeV2");
            let UiNotification::EnvelopeV2(env) = notif else {
                panic!("expected EnvelopeV2");
            };
            assert_eq!(env.envelope.thread_id, "main");
            seqs.push(env.envelope.seq);
            if let octos_ui_protocol::ui_protocol::PayloadV2::AssistantDelta {
                assistant_segment_id,
                ..
            } = env.envelope.payload
            {
                seg_ids.push(assistant_segment_id);
            }
        }
        assert_eq!(seqs, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(seg_ids.len(), 2);
        assert_ne!(
            seg_ids[0], seg_ids[1],
            "tool calls bump assistant_segment_id"
        );
    }

    #[test]
    fn approvals_questions_plan_warning_and_absorbed_events() {
        let mut st = V2State::new();
        st.bind_turn("local:api:s1", "trn_1");

        // Approval requested with command details
        let appr = st.translate_notification(
            "approval/requested",
            json!({
                "session_id": "local:api:s1", "turn_id": "trn_1", "event_seq": 1,
                "event_type": "approval/requested",
                "payload": {
                    "request_id": "apr_123", "session_id": "local:api:s1", "turn_id": "trn_1",
                    "tool_name": "shell", "summary": "Run cargo test",
                    "input": { "command": "cargo test" },
                    "created_at": "2026-12-20T00:00:00Z"
                }
            }),
        );
        let UiNotification::ApprovalRequested(req) =
            UiNotification::from_method_and_params(&appr[0].0, appr[0].1.clone()).unwrap()
        else {
            panic!("expected ApprovalRequested");
        };
        assert_eq!(
            req.typed_details
                .unwrap()
                .command
                .unwrap()
                .command_line
                .as_deref(),
            Some("cargo test")
        );

        // Approval respond roundtrip
        let (_, wire_params, ctx) = st.translate_request(
            "approval/respond",
            &json!({
                "session_id": "local:api:s1",
                "approval_id": req.approval_id.0.to_string(),
                "decision": "approve",
                "approval_scope": "session"
            }),
        );
        assert_eq!(wire_params["request_id"], "apr_123");
        assert_eq!(wire_params["decision"], "allow_session");
        let resp: ApprovalRespondResult =
            serde_json::from_value(st.translate_response(&ctx, json!({ "ok": true }))).unwrap();
        assert!(resp.accepted && resp.runtime_resumed);

        // User question requested -> respond -> answered translates to cancelled(reason=answered)
        let q = st.translate_notification(
            "user_question/requested",
            json!({
                "session_id": "local:api:s1", "turn_id": "trn_1", "event_seq": 2,
                "event_type": "user_question/requested",
                "payload": {
                    "request_id": "qst_456", "session_id": "local:api:s1", "turn_id": "trn_1",
                    "questions": [{
                        "id": "framework", "question": "Pick one",
                        "options": ["A", "B"], "multi_select": false
                    }],
                    "created_at": "2026-12-20T00:00:00Z"
                }
            }),
        );
        let UiNotification::UserQuestionRequested(qreq) =
            UiNotification::from_method_and_params(&q[0].0, q[0].1.clone()).unwrap()
        else {
            panic!("expected UserQuestionRequested");
        };
        assert!(qreq.questions[0].allow_free_text);
        let (_, q_wire, q_ctx) = st.translate_request(
            "user_question/respond",
            &json!({
                "session_id": "local:api:s1",
                "question_id": qreq.question_id.0.to_string(),
                "answers": [{ "selected_labels": ["A"] }]
            }),
        );
        assert_eq!(q_wire["request_id"], "qst_456");
        assert_eq!(q_wire["answers"]["framework"], "A");
        let q_resp: UserQuestionRespondResult =
            serde_json::from_value(st.translate_response(&q_ctx, json!({ "ok": true }))).unwrap();
        assert!(q_resp.accepted);

        let answered = st.translate_notification(
            "user_question/answered",
            json!({
                "session_id": "local:api:s1", "turn_id": "trn_1", "event_seq": 3,
                "event_type": "user_question/answered",
                "payload": { "request_id": "qst_456", "answers": {} }
            }),
        );
        let UiNotification::UserQuestionCancelled(qc) =
            UiNotification::from_method_and_params(&answered[0].0, answered[0].1.clone()).unwrap()
        else {
            panic!("expected UserQuestionCancelled");
        };
        assert_eq!(qc.reason, "answered");

        // Plan updated coerces "failed" safely
        let plan = st.translate_notification(
            "plan/updated",
            json!({
                "session_id": "local:api:s1", "turn_id": "trn_1", "event_seq": 4,
                "event_type": "plan/updated",
                "payload": { "steps": [{ "id": "1", "title": "Build", "status": "failed" }] }
            }),
        );
        let UiNotification::PlanUpdated(pe) =
            UiNotification::from_method_and_params(&plan[0].0, plan[0].1.clone()).unwrap()
        else {
            panic!("expected PlanUpdated");
        };
        assert_eq!(pe.plan.items.len(), 1);

        // Absorbed notifications return empty vec
        for absorbed in [
            "progress/updated",
            "model/response",
            "goal/updated",
            "team/grant/revoked",
        ] {
            assert!(st.translate_notification(absorbed, json!({})).is_empty());
        }
    }

    #[test]
    fn diff_parser_and_preview_id_preservation() {
        let mut st = V2State::new();
        let pid = Uuid::new_v4().to_string();
        let (_, _, ctx) = st.translate_request(
            "diff/preview/get",
            &json!({ "session_id": "local:api:s1", "preview_id": pid }),
        );
        let raw_diff = "\
diff --git a/src/lib.rs b/src/lib.rs
index 111..222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,3 +1,3 @@
 fn a() {}
-fn old() {}
+fn new() {}
 fn b() {}
";
        let res = st.translate_response(
            &ctx,
            json!({ "diff": raw_diff, "files_changed": ["src/lib.rs"] }),
        );
        let decoded: DiffPreviewGetResult = serde_json::from_value(res).unwrap();
        assert_eq!(decoded.preview.preview_id.0.to_string(), pid);
        assert_eq!(decoded.preview.files.len(), 1);
        assert_eq!(decoded.preview.files[0].path, "src/lib.rs");
        assert_eq!(decoded.preview.files[0].hunks[0].lines.len(), 4);
    }

    #[test]
    fn permission_llm_inventory_skills_onboarding_and_auth_expired() {
        let mut st = V2State::new();

        // Permission profile list/set
        let (_, _, p_ctx) = st.translate_request(
            "permission/profile/list",
            &json!({ "session_id": "local:api:s1" }),
        );
        let plist: PermissionProfileListResult = serde_json::from_value(
            st.translate_response(&p_ctx, json!({ "profiles": [], "current_profile": "full" })),
        )
        .unwrap();
        assert_eq!(plist.profiles.len(), 3);

        let (_, set_wire, set_ctx) = st.translate_request(
            "permission/profile/set",
            &json!({ "session_id": "local:api:s1", "update": { "mode": "read_only" } }),
        );
        assert_eq!(set_wire["profile"], "read_only");
        let pset: PermissionProfileSetResult = serde_json::from_value(
            st.translate_response(&set_ctx, json!({ "ok": true, "profile": "read_only" })),
        )
        .unwrap();
        assert!(pset.applied);

        // Profile local create
        let (_, _, plc_ctx) = st.translate_request(
            "profile/local/create",
            &json!({ "requested_id": "dev", "name": "Dev" }),
        );
        let plc: ProfileLocalCreateResult = serde_json::from_value(st.translate_response(
            &plc_ctx,
            json!({
                "profile": { "id": "local", "name": "Dev", "created_at": "2026-12-20T00:00:00Z", "updated_at": "2026-12-20T00:00:00Z" },
                "user": { "id": "local", "email": "local@octos.local", "name": "Local", "role": "admin", "created_at": "2026-12-20T00:00:00Z" },
                "created": true
            }),
        ))
        .unwrap();
        assert_eq!(plc.profile_id, "local");
        assert!(plc.created);

        // LLM catalog -> list -> select -> delete
        let (_, _, cat_ctx) = st.translate_request("profile/llm/catalog", &json!({}));
        let cat = st.translate_response(
            &cat_ctx,
            json!({
                "providers": [{
                    "provider": "openai", "display_name": "OpenAI",
                    "default_base_url": "https://api.openai.com/v1",
                    "default_models": ["gpt-5"], "supports_effort": true
                }]
            }),
        );
        assert!(cat["families"]["openai"]["models"][0]["id"] == "gpt-5");

        let (_, _, list_ctx) = st.translate_request(
            "profile/llm/list",
            &json!({ "session_id": "local:api:s1", "profile_id": "local" }),
        );
        let listed = st.translate_response(
            &list_ctx,
            json!({
                "routes": [{
                    "id": "llm_1", "profile_id": "local", "provider": "openai",
                    "label": "OpenAI", "base_url": "https://api.openai.com/v1",
                    "has_api_key": true, "models": ["gpt-5"], "is_default": true
                }],
                "default_model": "gpt-5"
            }),
        );
        assert_eq!(listed["models"][0]["model"], "gpt-5");
        assert_eq!(listed["models"][0]["selected"], true);

        let (_, sel_wire, sel_ctx) = st.translate_request(
            "profile/llm/select",
            &json!({ "session_id": "local:api:s1", "family_id": "openai", "model_id": "gpt-5" }),
        );
        assert_eq!(sel_wire["route_id"], "llm_1");
        let sel_res =
            st.translate_response(&sel_ctx, json!({ "profile": { "default_model": "gpt-5" } }));
        assert_eq!(sel_res["applied"], true);

        // Onboarding workspace_create joins parent + name
        let (_, wc_wire, wc_ctx) = st.translate_request(
            "onboarding/workspace_create",
            &json!({ "parent": "/tmp", "name": "proj" }),
        );
        assert_eq!(wc_wire["path"], "/tmp/proj");
        let wc_res =
            st.translate_response(&wc_ctx, json!({ "path": "/tmp/proj", "created": true }));
        assert_eq!(wc_res["canonical_path"], "/tmp/proj");

        // Skills aliasing
        let (sk_wire_method, _, sk_ctx) =
            st.translate_request("profile/skills/list", &json!({ "profile_id": "local" }));
        assert_eq!(sk_wire_method, "skill/list");
        let sk_res = st.translate_response(
            &sk_ctx,
            json!({ "skills": [{ "name": "rust", "path": "/tmp/rust" }] }),
        );
        assert_eq!(sk_res["count"], 1);

        // Session fork & turn interrupt & turn state get
        let (_, _, fk_ctx) = st.translate_request(
            "session/fork",
            &json!({ "session_id": "local:api:s1", "new_chat_id": "branch" }),
        );
        let fk: SessionForkResult = serde_json::from_value(st.translate_response(
            &fk_ctx,
            json!({
                "session": {
                    "session_id": "ses_forked", "owner_user_id": "local", "profile_id": "local",
                    "workspace_root": "/tmp", "title": "branch", "permission_profile": "sandbox",
                    "message_count": 2, "created_at": "2026-12-20T00:00:00Z", "updated_at": "2026-12-20T00:00:00Z"
                }
            }),
        ))
        .unwrap();
        assert_eq!(fk.new_session_id.0, "local:api:ses_forked");
        assert_eq!(fk.copied_messages, 2);

        let (_, _, ti_ctx) = st.translate_request(
            "turn/interrupt",
            &json!({ "session_id": "local:api:s1", "turn_id": Uuid::nil().to_string() }),
        );
        let ti: TurnInterruptResult = serde_json::from_value(
            st.translate_response(&ti_ctx, json!({ "ok": true, "interrupted": true })),
        )
        .unwrap();
        assert!(ti.interrupted);

        let (_, _, ts_ctx) = st.translate_request(
            "turn/state/get",
            &json!({ "session_id": "local:api:s1", "turn_id": Uuid::nil().to_string() }),
        );
        let ts: TurnStateGetResult = serde_json::from_value(st.translate_response(
            &ts_ctx,
            json!({ "session_id": "local:api:s1", "running": false, "pending_approvals": [], "pending_questions": [] }),
        ))
        .unwrap();
        assert_eq!(ts.running, Some(false));

        // Auth expired detection
        assert!(is_v2_auth_expired_error(&RpcError::new(
            -32003,
            "authentication session expired or revoked"
        )));
        assert!(!is_v2_auth_expired_error(&RpcError::new(
            -32003,
            "cannot modify another profile's LLM route"
        )));
    }
}
