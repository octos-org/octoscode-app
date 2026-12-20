//! Transport-agnostic UI Protocol core shared by the WebSocket and stdio
//! transports. Everything here operates on JSON-RPC *text frames* and the
//! `OutboundCommand` / `TransportEvent` channel types — it never touches the
//! byte transport itself. The `ws` and `stdio` modules own the socket / pipe
//! and delegate command dispatch (`build_outbound`) and inbound handling
//! (`handle_inbound_text`) here so there is a single source of truth for the
//! wire contract regardless of how frames travel.

use std::collections::HashMap;

use octos_ui_protocol::ui_protocol::UiNotification;
use octos_ui_protocol::ui_protocol::{
    methods, ApprovalRespondResult, DiffPreviewGetResult, RpcError, TaskOutputReadResult, UiCursor,
    UiRpcResult,
};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use octos_core::SessionKey;

use crate::capability::Capabilities;
use crate::cursor::{CursorPersist, CursorStore};
use crate::jsonrpc::{serialize_request, JsonRpcId, RpcEnvelope, RpcRegistry};
use crate::v2::{
    is_v2_auth_expired_error, is_v2_capabilities_reply, is_v2_server_instance_reply,
    is_v2_session_open_reply, OpenProbe, Protocol, V2RequestCtx, V2State,
};
use crate::{ConnectionState, LifecycleResult, OutboundCommand, TransportEvent};

/// Bounded channel depth for both the outbound command queue and the inbound
/// event queue (shared by every transport).
pub const CHANNEL_BUFFER: usize = 64;

pub(crate) struct PendingRequest {
    /// The client-facing method name, owned: generic `Request` carries a runtime string.
    pub(crate) method: String,
    pub(crate) reply: PendingReply,
    /// Per-request translation context when sent in [`Protocol::V2`].
    pub(crate) v2_ctx: Option<Box<V2RequestCtx>>,
    /// Captured `session/open` fields while still in [`Protocol::V1`] so an
    /// auto-detected v2 reply can preserve client scope and recover `cwd` /
    /// aliased `ses_...` ids.
    pub(crate) open_probe: Option<Box<OpenProbe>>,
}

pub(crate) enum PendingReply {
    Lifecycle,
    TrackedOpen { session_id: String, generation: u64 },
    Approval(oneshot::Sender<Result<ApprovalRespondResult, RpcError>>),
    DiffPreview(oneshot::Sender<Result<DiffPreviewGetResult, RpcError>>),
    TaskOutput(oneshot::Sender<Result<TaskOutputReadResult, RpcError>>),
    /// `session/list` — result re-emitted as `TransportEvent::SessionsListed`.
    SessionList,
    /// `session/hydrate` — result re-emitted as
    /// `TransportEvent::SessionHydrated` tagged with the session key.
    SessionHydrate { session_id: String },
    /// A generic JSON-RPC request (`OutboundCommand::Request`): the raw
    /// `result` value or the server's `RpcError` goes straight back on the
    /// caller's oneshot. No event is emitted.
    Generic(oneshot::Sender<Result<Value, RpcError>>),
    /// A `session/open` the transport re-sent itself after the shell's kernel
    /// restarted (see `kernel`): it brings the connection back to `Live`,
    /// and the app, which already holds the session, hears nothing else.
    Reopen,
    /// Internal `config/capabilities/list` sent after auto-detecting OUP v2 on
    /// a `session/open` reply, before delivering the original `session/open`.
    InternalCapsThenOpen {
        orig_pending: Box<PendingRequest>,
        v2_ctx: Box<V2RequestCtx>,
        raw_open_result: Value,
    },
    /// Internal `session/delete` sent after auto-detecting OUP v2 on a
    /// `session/open` reply that created a mismatched session (wrong workspace
    /// or aliased `ses_...` id), followed by `config/capabilities/list` and a
    /// corrective `session/open`.
    InternalDeleteThenCapsAndReopen {
        orig_pending: Box<PendingRequest>,
        reopen_wire_params: Value,
        v2_ctx: Box<V2RequestCtx>,
    },
    /// Internal `config/capabilities/list` sent before a corrective
    /// `session/open` on OUP v2 auto-detection.
    InternalCapsThenReopen {
        orig_pending: Box<PendingRequest>,
        reopen_wire_params: Value,
        v2_ctx: Box<V2RequestCtx>,
    },
    /// Internal `session/hydrate` chained after a v2 `session/rollback` to
    /// build `SessionRollbackResult { dropped_turns, thread }`.
    InternalRollbackHydrate {
        orig_pending: Box<PendingRequest>,
        hydrate_ctx: Box<V2RequestCtx>,
        dropped_turns: u32,
    },
}

/// Outcome of handling one inbound JSON-RPC text frame.
#[derive(Default)]
pub(crate) struct InboundOutcome {
    pub(crate) state: Option<ConnectionState>,
    pub(crate) auth_expired: bool,
    pub(crate) follow_ups: Vec<(JsonRpcId, String, PendingRequest)>,
}

/// Per-connection mutable state: the replay cursor, in-flight requests keyed
/// by JSON-RPC id, and the id registry.
pub(crate) struct SharedState {
    /// Per-session replay cursors (W08 multi-session). Keyed by `SessionKey`
    /// so concurrent live sessions never clobber each other's replay position.
    pub(crate) cursors: CursorStore,
    /// One-shot legacy seed: the single `TransportConfig.cursor` (usually None),
    /// applied to the first bracketed `session/open` that has no stored cursor.
    pub(crate) pending_initial: Option<UiCursor>,
    pub(crate) pending: HashMap<JsonRpcId, PendingRequest>,
    pub(crate) registry: std::sync::Arc<RpcRegistry>,
    /// The sessions opened on this connection, as last opened: the kernel
    /// transport opens them again (from their cursors) on a new kernel.
    pub(crate) opened: HashMap<SessionKey, octos_ui_protocol::ui_protocol::SessionOpenParams>,
    /// Active wire protocol (`V1` pass-through by default, auto-upgraded to
    /// `V2` when talking to an Octos 3.0 `octos-ui/v2` server).
    pub(crate) protocol: Protocol,
}

impl SharedState {
    pub(crate) fn new(
        cursor: Option<UiCursor>,
        persist: Option<std::sync::Arc<dyn CursorPersist>>,
    ) -> Self {
        Self {
            cursors: match persist {
                Some(p) => CursorStore::new_persisted(p),
                None => CursorStore::new(),
            },
            pending_initial: cursor,
            pending: HashMap::new(),
            registry: std::sync::Arc::new(RpcRegistry::new()),
            opened: HashMap::new(),
            protocol: Protocol::V1,
        }
    }
}

/// Result of translating an `OutboundCommand` into a wire frame. The transport
/// sends `frame` its own way (WS text message / stdin line) and, on a
/// successful send, records `pending` under `id`.
pub(crate) enum Outbound {
    Send {
        id: JsonRpcId,
        frame: String,
        pending: Option<PendingRequest>,
    },
    /// Serialization failed — skip this command (already logged).
    Skip,
    /// `OutboundCommand::Disconnect` — the transport should drain and exit.
    Disconnect,
}

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

fn extract_open_probe(body: &Value) -> OpenProbe {
    let opt = |key: &str| {
        body.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    };
    OpenProbe {
        client_session_id: opt("session_id").unwrap_or_default(),
        cwd: opt("cwd").or_else(|| opt("workspace_root")),
        profile_id: opt("profile_id"),
    }
}

fn serialize_outbound(
    shared: &mut SharedState,
    client_method: String,
    body: Value,
    reply: Option<PendingReply>,
) -> Outbound {
    let id = shared.registry.next_id();
    match &mut shared.protocol {
        Protocol::V1 => {
            let open_probe = (client_method == methods::SESSION_OPEN)
                .then(|| Box::new(extract_open_probe(&body)));
            match serialize_request(&id, &client_method, &body) {
                Ok(frame) => Outbound::Send {
                    id,
                    frame,
                    pending: reply.map(|reply| PendingRequest {
                        method: client_method,
                        reply,
                        v2_ctx: None,
                        open_probe,
                    }),
                },
                Err(e) => {
                    log::warn!("transport: serialize {client_method}: {e}");
                    Outbound::Skip
                }
            }
        }
        Protocol::V2(v2) => {
            let (wire_method, wire_body, v2_ctx) = v2.translate_request(&client_method, &body);
            match serialize_request(&id, &wire_method, &wire_body) {
                Ok(frame) => Outbound::Send {
                    id,
                    frame,
                    pending: reply.map(|reply| PendingRequest {
                        method: client_method,
                        reply,
                        v2_ctx: Some(Box::new(v2_ctx)),
                        open_probe: None,
                    }),
                },
                Err(e) => {
                    log::warn!("transport: serialize {wire_method}: {e}");
                    Outbound::Skip
                }
            }
        }
    }
}

/// Translate an `OutboundCommand` into a serialized JSON-RPC request frame plus
/// the `PendingReply` to record when it is sent. Consumes a fresh id from the
/// registry. Transport-agnostic: the caller owns the actual write.
pub(crate) fn build_outbound(cmd: OutboundCommand, shared: &mut SharedState) -> Outbound {
    // A generic JSON-RPC request carries a runtime method name and wants the
    // raw `result`. It rides the SAME `serialize_request` + `RpcRegistry` path
    // as the typed commands below; only the method string is dynamic.
    let cmd = match cmd {
        OutboundCommand::Request { method, params, reply } => {
            return serialize_outbound(shared, method, params, Some(PendingReply::Generic(reply)));
        }
        other => other,
    };
    let (method, body, pending): (&'static str, Value, Option<PendingReply>) = match cmd {
        OutboundCommand::OpenSession(mut params) => {
            // Resume bracket: replay from THIS session's last cursor (W08
            // multi-session), falling back to the one-shot legacy seed for the
            // very first open. Per-session so concurrent sessions never share a
            // cursor.
            if params.after.is_none() {
                params.after = shared
                    .cursors
                    .get(&params.session_id)
                    .cloned()
                    .or_else(|| shared.pending_initial.take());
            }
            shared.opened.insert(params.session_id.clone(), params.clone());
            (methods::SESSION_OPEN, to_value(&params), Some(PendingReply::Lifecycle))
        }
        OutboundCommand::OpenSessionTracked { mut params, generation } => {
            if params.after.is_none() {
                params.after = shared.cursors.get(&params.session_id).cloned()
                    .or_else(|| shared.pending_initial.take());
            }
            let session_id = params.session_id.0.clone();
            shared.opened.insert(params.session_id.clone(), params.clone());
            (methods::SESSION_OPEN, to_value(&params),
                Some(PendingReply::TrackedOpen { session_id, generation }))
        }
        OutboundCommand::OpenSessionFresh(params) => {
            // Open WITHOUT a replay bracket (`params.after` stays None). With
            // per-session cursors (W08) there is no shared cursor to reset —
            // every other session keeps its own replay position.
            shared.opened.insert(params.session_id.clone(), params.clone());
            (methods::SESSION_OPEN, to_value(&params), Some(PendingReply::Lifecycle))
        }
        OutboundCommand::StartTurn(p) => {
            (methods::TURN_START, to_value(&p), Some(PendingReply::Lifecycle))
        }
        OutboundCommand::InterruptTurn(p) => {
            (methods::TURN_INTERRUPT, to_value(&p), Some(PendingReply::Lifecycle))
        }
        OutboundCommand::SendApprovalResponse { params, reply } => {
            (methods::APPROVAL_RESPOND, to_value(&params), Some(PendingReply::Approval(reply)))
        }
        OutboundCommand::FetchDiffPreview { params, reply } => {
            (methods::DIFF_PREVIEW_GET, to_value(&params), Some(PendingReply::DiffPreview(reply)))
        }
        OutboundCommand::RequestTaskOutput { params, reply } => {
            (methods::TASK_OUTPUT_READ, to_value(&params), Some(PendingReply::TaskOutput(reply)))
        }
        OutboundCommand::ListSessions => (
            methods::SESSION_LIST,
            // `cwd: None` = legacy per-profile listing; the field is
            // skip_serializing_if so the wire shape stays the historical
            // empty object.
            to_value(&octos_ui_protocol::ui_protocol::SessionListParams { cwd: None, ..Default::default() }),
            Some(PendingReply::SessionList),
        ),
        OutboundCommand::HydrateSession { session_id } => (
            methods::SESSION_HYDRATE,
            to_value(&octos_ui_protocol::ui_protocol::SessionHydrateParams {
                session_id: octos_core::SessionKey(session_id.clone()),
                // A first read of the transcript, not a continuation of a
                // bounded range; absent on the wire, as before.
                message_cursor: None,
                after: None,
                include: vec!["messages".to_owned()],
            }),
            Some(PendingReply::SessionHydrate { session_id }),
        ),
        OutboundCommand::Disconnect => return Outbound::Disconnect,
        // Handled by the early return above; unreachable here.
        OutboundCommand::Request { .. } => unreachable!("Request is routed before this match"),
    };

    serialize_outbound(shared, method.to_string(), body, pending)
}

/// `session/open` frames for every session opened on this connection, each
/// from its own replay cursor, for a new kernel after a restart. The caller
/// sends them and records each `pending` under its `id`.
pub(crate) fn build_reopens(shared: &mut SharedState) -> Vec<(JsonRpcId, String, PendingRequest)> {
    let opened: Vec<_> = shared.opened.values().cloned().collect();
    let mut out = Vec::new();
    for mut params in opened {
        params.after = shared.cursors.get(&params.session_id).cloned();
        let body = to_value(&params);
        let id = shared.registry.next_id();
        match &mut shared.protocol {
            Protocol::V1 => {
                let open_probe = Some(Box::new(extract_open_probe(&body)));
                match serialize_request(&id, methods::SESSION_OPEN, &body) {
                    Ok(frame) => out.push((
                        id,
                        frame,
                        PendingRequest {
                            method: methods::SESSION_OPEN.to_string(),
                            reply: PendingReply::Reopen,
                            v2_ctx: None,
                            open_probe,
                        },
                    )),
                    Err(e) => log::warn!("transport: serialize session/open (reopen): {e}"),
                }
            }
            Protocol::V2(v2) => {
                let (wire_method, wire_body, v2_ctx) =
                    v2.translate_request(methods::SESSION_OPEN, &body);
                match serialize_request(&id, &wire_method, &wire_body) {
                    Ok(frame) => out.push((
                        id,
                        frame,
                        PendingRequest {
                            method: methods::SESSION_OPEN.to_string(),
                            reply: PendingReply::Reopen,
                            v2_ctx: Some(Box::new(v2_ctx)),
                            open_probe: None,
                        },
                    )),
                    Err(e) => log::warn!("transport: serialize session/open (reopen): {e}"),
                }
            }
        }
    }
    out
}

fn unwrap_orig_pending(mut pending: PendingRequest) -> PendingRequest {
    loop {
        match pending.reply {
            PendingReply::InternalCapsThenOpen { orig_pending, .. }
            | PendingReply::InternalDeleteThenCapsAndReopen { orig_pending, .. }
            | PendingReply::InternalCapsThenReopen { orig_pending, .. }
            | PendingReply::InternalRollbackHydrate { orig_pending, .. } => {
                pending = *orig_pending;
            }
            _ => return pending,
        }
    }
}

/// Fail every request still waiting for a reply: the kernel that would have
/// answered is gone. Lifecycle requests surface as `TransportEvent::RpcError`
/// (the app shows a turn that could not start), the rest through their reply.
pub(crate) async fn fail_all_pending(shared: &mut SharedState, events: &mpsc::Sender<TransportEvent>, error: RpcError) {
    let pending: Vec<_> = shared.pending.drain().collect();
    for (id, pending) in pending {
        match unwrap_orig_pending(pending) {
            PendingRequest { reply: PendingReply::TrackedOpen { session_id, generation }, .. } => {
                emit(events, TransportEvent::SessionOpenTrackedError {
                    session_id, generation, error: error.clone(),
                }).await;
            }
            other => {
                let method = other.method.to_owned();
                let surface = matches!(other.reply, PendingReply::Lifecycle);
                fail_pending(other, error.clone());
                if surface {
                    emit(events, TransportEvent::RpcError { request_id: id, method, error: error.clone() }).await;
                }
            }
        }
    }
}

/// `message/delta` is the only ephemeral notification per
/// `03-PROTOCOL-CONTRACT.md` § "Live streaming output".
pub(crate) fn is_ephemeral_method(method: &str) -> bool {
    method == methods::MESSAGE_DELTA
}

/// Hand `evt` to the consumer, WAITING for room in the bounded event channel.
///
/// Nothing is dropped: not a reply, an error reply, a notification or a
/// connection-state change. A reply in particular may be the only answer to a
/// request the consumer is counting on — a history read, a `session/open` —
/// and a consumer that never hears it stays one reply behind for good. When
/// the consumer is slow, the read loop waits here and TCP flow control
/// reaches the server, which is how notifications were already delivered.
/// Only a consumer that is gone (the receiver dropped) ends delivery, and
/// then there is nobody left to tell.
pub(crate) async fn emit(events: &mpsc::Sender<TransportEvent>, evt: TransportEvent) {
    if let Err(mpsc::error::SendError(evt)) = events.send(evt).await {
        log::debug!("transport: event receiver closed; {} not delivered", event_kind(&evt));
    }
}

/// A short name for an event (logs; a reply's payload can be large).
fn event_kind(evt: &TransportEvent) -> &'static str {
    match evt {
        TransportEvent::ConnectionState(_) => "a connection state",
        TransportEvent::AuthExpired => "auth_expired",
        TransportEvent::DurableNotification { .. } => "a notification",
        TransportEvent::EphemeralNotification { .. } => "a live delta",
        TransportEvent::RpcResult(_) => "a reply",
        TransportEvent::SessionOpenTracked { .. } => "a tracked open reply",
        TransportEvent::SessionOpenTrackedError { .. } => "a tracked open error",
        TransportEvent::RpcError { .. } => "an error reply",
        TransportEvent::CapabilityNegotiated(_) => "the capabilities",
        TransportEvent::SessionsListed { .. } => "a session/list reply",
        TransportEvent::SessionHydrated { .. } => "a session/hydrate reply",
    }
}

fn enqueue_follow_up(
    shared: &mut SharedState,
    wire_method: &str,
    wire_params: &Value,
    pending: PendingRequest,
    follow_ups: &mut Vec<(JsonRpcId, String, PendingRequest)>,
) {
    let id = shared.registry.next_id();
    match serialize_request(&id, wire_method, wire_params) {
        Ok(frame) => follow_ups.push((id, frame, pending)),
        Err(e) => log::warn!("transport: serialize follow-up {wire_method}: {e}"),
    }
}

fn trim_trailing_slash(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') {
        "/"
    } else {
        trimmed
    }
}

async fn emit_rpc_error_for_pending(
    id: JsonRpcId,
    pending: PendingRequest,
    error: RpcError,
    events: &mpsc::Sender<TransportEvent>,
) {
    match unwrap_orig_pending(pending) {
        PendingRequest { reply: PendingReply::TrackedOpen { session_id, generation }, .. } => {
            emit(events, TransportEvent::SessionOpenTrackedError {
                session_id,
                generation,
                error,
            })
            .await;
        }
        other => {
            let method = other.method.to_owned();
            let reopen = matches!(other.reply, PendingReply::Reopen);
            fail_pending(other, error.clone());
            if !reopen {
                emit(events, TransportEvent::RpcError {
                    request_id: id,
                    method,
                    error,
                })
                .await;
            }
        }
    }
}

/// Inbound text-frame dispatcher. Returns any `ConnectionState` transition,
/// whether the frame signaled v2 auth expiry, and any internal follow-up
/// requests the caller should transmit on the socket / host port.
pub(crate) async fn handle_inbound_text(
    text: &str,
    shared: &mut SharedState,
    events: &mpsc::Sender<TransportEvent>,
    state: &mut ConnectionState,
) -> InboundOutcome {
    let mut outcome = InboundOutcome::default();
    let env = match RpcEnvelope::parse(text) {
        Ok(e) => e,
        Err(e) => {
            log::warn!("transport: bad json frame: {e}");
            return outcome;
        }
    };
    match env {
        RpcEnvelope::Notification(n) => {
            match &mut shared.protocol {
                Protocol::V1 => {
                    handle_notification(&n.method, n.params, shared, events).await;
                }
                Protocol::V2(v2) => {
                    let translated = v2.translate_notification(&n.method, n.params);
                    for (method, params) in translated {
                        handle_notification(&method, params, shared, events).await;
                    }
                }
            }
            outcome
        }
        RpcEnvelope::Response(r) => {
            let Some(mut pending) = shared.pending.remove(&r.id) else {
                log::warn!("transport: response for unknown id {}", r.id);
                return outcome;
            };

            // 1) Internal follow-up replies (v2 auto-detection & rollback hydration).
            match pending.reply {
                PendingReply::InternalCapsThenOpen { orig_pending, v2_ctx, raw_open_result } => {
                    if let Protocol::V2(ref mut v2) = shared.protocol {
                        let _ = v2.translate_and_cache_capabilities(&r.result);
                        let translated = v2.translate_session_open_result(&v2_ctx, &raw_open_result);
                        outcome.state = handle_response(*orig_pending, translated, events, state).await;
                    }
                    return outcome;
                }
                PendingReply::InternalDeleteThenCapsAndReopen {
                    orig_pending,
                    reopen_wire_params,
                    v2_ctx,
                } => {
                    enqueue_follow_up(
                        shared,
                        methods::CONFIG_CAPABILITIES_LIST,
                        &serde_json::json!({}),
                        PendingRequest {
                            method: methods::CONFIG_CAPABILITIES_LIST.to_owned(),
                            reply: PendingReply::InternalCapsThenReopen {
                                orig_pending,
                                reopen_wire_params,
                                v2_ctx,
                            },
                            v2_ctx: None,
                            open_probe: None,
                        },
                        &mut outcome.follow_ups,
                    );
                    return outcome;
                }
                PendingReply::InternalCapsThenReopen {
                    mut orig_pending,
                    reopen_wire_params,
                    v2_ctx,
                } => {
                    if let Protocol::V2(ref mut v2) = shared.protocol {
                        let _ = v2.translate_and_cache_capabilities(&r.result);
                    }
                    orig_pending.v2_ctx = Some(v2_ctx);
                    enqueue_follow_up(
                        shared,
                        methods::SESSION_OPEN,
                        &reopen_wire_params,
                        *orig_pending,
                        &mut outcome.follow_ups,
                    );
                    return outcome;
                }
                PendingReply::InternalRollbackHydrate {
                    orig_pending,
                    hydrate_ctx,
                    dropped_turns,
                } => {
                    if let Protocol::V2(ref mut v2) = shared.protocol {
                        let thread = v2.translate_session_hydrate_result(&hydrate_ctx, &r.result);
                        let combined = serde_json::json!({
                            "dropped_turns": dropped_turns,
                            "thread": thread,
                        });
                        outcome.state = handle_response(*orig_pending, combined, events, state).await;
                    }
                    return outcome;
                }
                _ => {}
            }

            // 2) Auto-detect OUP v2 while still in V1 pass-through mode.
            if matches!(shared.protocol, Protocol::V1) {
                if pending.method == methods::CONFIG_CAPABILITIES_LIST
                    && is_v2_capabilities_reply(&r.result)
                {
                    let mut v2 = Box::new(V2State::new());
                    let translated = v2.translate_and_cache_capabilities(&r.result);
                    shared.protocol = Protocol::V2(v2);
                    outcome.state = handle_response(pending, translated, events, state).await;
                    return outcome;
                }
                if pending.method == "server/instance.get" && is_v2_server_instance_reply(&r.result) {
                    shared.protocol = Protocol::V2(Box::new(V2State::new()));
                    outcome.state = handle_response(pending, r.result, events, state).await;
                    return outcome;
                }
                if pending.method == methods::SESSION_OPEN && is_v2_session_open_reply(&r.result) {
                    let mut v2 = Box::new(V2State::new());
                    let probe = pending.open_probe.take();
                    let created = r.result.get("created").and_then(Value::as_bool).unwrap_or(false);
                    let returned_sid = r
                        .result
                        .pointer("/session/session_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let returned_ws = r
                        .result
                        .pointer("/session/workspace_root")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let aliased_ses = probe
                        .as_ref()
                        .and_then(|p| V2State::extract_ses_suffix(&p.client_session_id));
                    let aliased_mismatch =
                        created && aliased_ses.is_some_and(|ses| returned_sid != ses);
                    let cwd_mismatch = created
                        && probe
                            .as_ref()
                            .and_then(|p| p.cwd.as_deref())
                            .is_some_and(|cwd| {
                                !cwd.is_empty()
                                    && trim_trailing_slash(cwd) != trim_trailing_slash(returned_ws)
                            });

                    if aliased_mismatch || cwd_mismatch {
                        let mut orig_params = serde_json::Map::new();
                        if let Some(p) = &probe {
                            if !p.client_session_id.is_empty() {
                                orig_params.insert(
                                    "session_id".into(),
                                    Value::String(p.client_session_id.clone()),
                                );
                            }
                            if let Some(cwd) = &p.cwd {
                                orig_params.insert("cwd".into(), Value::String(cwd.clone()));
                            }
                            if let Some(pid) = &p.profile_id {
                                orig_params.insert("profile_id".into(), Value::String(pid.clone()));
                            }
                        }
                        let (_, reopen_wire_params, v2_ctx) =
                            v2.translate_request(methods::SESSION_OPEN, &Value::Object(orig_params));
                        shared.protocol = Protocol::V2(v2);
                        enqueue_follow_up(
                            shared,
                            "session/delete",
                            &serde_json::json!({ "session_id": returned_sid }),
                            PendingRequest {
                                method: "session/delete".to_owned(),
                                reply: PendingReply::InternalDeleteThenCapsAndReopen {
                                    orig_pending: Box::new(pending),
                                    reopen_wire_params,
                                    v2_ctx: Box::new(v2_ctx),
                                },
                                v2_ctx: None,
                                open_probe: None,
                            },
                            &mut outcome.follow_ups,
                        );
                    } else {
                        let v2_ctx = V2RequestCtx {
                            client_method: methods::SESSION_OPEN.to_owned(),
                            wire_method: methods::SESSION_OPEN.to_owned(),
                            client_session_id: probe
                                .as_ref()
                                .map(|p| p.client_session_id.clone())
                                .filter(|s| !s.is_empty()),
                            wire_session_id: Some(returned_sid),
                            cwd: probe.as_ref().and_then(|p| p.cwd.clone()),
                            profile_id: probe.as_ref().and_then(|p| p.profile_id.clone()),
                            ..Default::default()
                        };
                        shared.protocol = Protocol::V2(v2);
                        enqueue_follow_up(
                            shared,
                            methods::CONFIG_CAPABILITIES_LIST,
                            &serde_json::json!({}),
                            PendingRequest {
                                method: methods::CONFIG_CAPABILITIES_LIST.to_owned(),
                                reply: PendingReply::InternalCapsThenOpen {
                                    orig_pending: Box::new(pending),
                                    v2_ctx: Box::new(v2_ctx),
                                    raw_open_result: r.result,
                                },
                                v2_ctx: None,
                                open_probe: None,
                            },
                            &mut outcome.follow_ups,
                        );
                    }
                    return outcome;
                }
            }

            // 3) OUP v2 response translation & chained rollback hydration.
            if let Protocol::V2(ref mut v2) = shared.protocol {
                if pending.method == "session/rollback" {
                    let ctx = pending.v2_ctx.take().map(|b| *b).unwrap_or_default();
                    let client_sid = ctx
                        .client_session_id
                        .clone()
                        .or_else(|| ctx.wire_session_id.clone())
                        .unwrap_or_default();
                    let dropped_turns = ctx.dropped_turns;
                    let (wire_method, wire_params, hydrate_ctx) = v2.translate_request(
                        methods::SESSION_HYDRATE,
                        &serde_json::json!({ "session_id": client_sid }),
                    );
                    enqueue_follow_up(
                        shared,
                        &wire_method,
                        &wire_params,
                        PendingRequest {
                            method: methods::SESSION_HYDRATE.to_owned(),
                            reply: PendingReply::InternalRollbackHydrate {
                                orig_pending: Box::new(pending),
                                hydrate_ctx: Box::new(hydrate_ctx),
                                dropped_turns,
                            },
                            v2_ctx: None,
                            open_probe: None,
                        },
                        &mut outcome.follow_ups,
                    );
                    return outcome;
                }
                if let Some(ctx) = pending.v2_ctx.take() {
                    let translated = v2.translate_response(&ctx, r.result);
                    outcome.state = handle_response(pending, translated, events, state).await;
                    return outcome;
                }
            }

            // 4) Pure OUP v1 pass-through.
            outcome.state = handle_response(pending, r.result, events, state).await;
            outcome
        }
        RpcEnvelope::ErrorResponse(er) => {
            if is_v2_auth_expired_error(&er.error) {
                outcome.auth_expired = true;
            }
            if let Some(id) = er.id.clone() {
                if let Some(pending) = shared.pending.remove(&id) {
                    if let Protocol::V2(ref mut v2) = shared.protocol {
                        if pending.method == methods::TURN_START {
                            if let Some(ctx) = &pending.v2_ctx {
                                if let (Some(wsid), Some(cid)) =
                                    (ctx.wire_session_id.as_deref(), ctx.client_turn_id)
                                {
                                    v2.cancel_queued_turn_start(wsid, cid);
                                }
                            }
                        }
                    }
                    match pending.reply {
                        PendingReply::InternalCapsThenOpen {
                            orig_pending,
                            v2_ctx,
                            raw_open_result,
                        } => {
                            if let Protocol::V2(ref mut v2) = shared.protocol {
                                let translated =
                                    v2.translate_session_open_result(&v2_ctx, &raw_open_result);
                                outcome.state =
                                    handle_response(*orig_pending, translated, events, state).await;
                            }
                        }
                        PendingReply::InternalDeleteThenCapsAndReopen {
                            orig_pending,
                            reopen_wire_params,
                            v2_ctx,
                        } => {
                            enqueue_follow_up(
                                shared,
                                methods::CONFIG_CAPABILITIES_LIST,
                                &serde_json::json!({}),
                                PendingRequest {
                                    method: methods::CONFIG_CAPABILITIES_LIST.to_owned(),
                                    reply: PendingReply::InternalCapsThenReopen {
                                        orig_pending,
                                        reopen_wire_params,
                                        v2_ctx,
                                    },
                                    v2_ctx: None,
                                    open_probe: None,
                                },
                                &mut outcome.follow_ups,
                            );
                        }
                        PendingReply::InternalCapsThenReopen {
                            mut orig_pending,
                            reopen_wire_params,
                            v2_ctx,
                        } => {
                            orig_pending.v2_ctx = Some(v2_ctx);
                            enqueue_follow_up(
                                shared,
                                methods::SESSION_OPEN,
                                &reopen_wire_params,
                                *orig_pending,
                                &mut outcome.follow_ups,
                            );
                        }
                        PendingReply::InternalRollbackHydrate { orig_pending, .. } => {
                            emit_rpc_error_for_pending(id, *orig_pending, er.error, events).await;
                        }
                        _ => {
                            emit_rpc_error_for_pending(id, pending, er.error, events).await;
                        }
                    }
                }
            } else {
                log::warn!("transport: error response missing id: {:?}", er.error);
            }
            outcome
        }
        RpcEnvelope::Request(req) => {
            log::warn!("transport: server initiated request {} (ignored)", req.method);
            outcome
        }
    }
}

async fn handle_response(
    pending: PendingRequest,
    result_value: Value,
    events: &mpsc::Sender<TransportEvent>,
    state: &mut ConnectionState,
) -> Option<ConnectionState> {
    let method = pending.method;
    match pending.reply {
        PendingReply::TrackedOpen { session_id, generation } => {
            match UiRpcResult::from_method_and_result(&method, result_value.clone()) {
                Ok(UiRpcResult::SessionOpen(result)) => {
                    let capabilities = Capabilities::parse(&result_value);
                    emit(events, TransportEvent::SessionOpenTracked {
                        session_id, generation, result, capabilities,
                    }).await;
                    if !matches!(state, ConnectionState::Live) {
                        *state = ConnectionState::Live;
                        return Some(ConnectionState::Live);
                    }
                }
                other => {
                    let message = format!("invalid session/open response: {other:?}");
                    emit(events, TransportEvent::SessionOpenTrackedError {
                        session_id, generation, error: RpcError::invalid_params(message),
                    }).await;
                }
            }
            None
        }
        PendingReply::Reopen => {
            if !matches!(state, ConnectionState::Live) {
                *state = ConnectionState::Live;
                return Some(ConnectionState::Live);
            }
            None
        }
        PendingReply::Lifecycle => {
            match UiRpcResult::from_method_and_result(&method, result_value.clone()) {
                Ok(UiRpcResult::SessionOpen(open)) => {
                    let caps = Capabilities::parse(&result_value);
                    emit(events, TransportEvent::CapabilityNegotiated(caps)).await;
                    emit(events, TransportEvent::RpcResult(LifecycleResult::SessionOpen(open))).await;
                    if !matches!(state, ConnectionState::Live) {
                        *state = ConnectionState::Live;
                        return Some(ConnectionState::Live);
                    }
                    None
                }
                Ok(UiRpcResult::TurnStart(r)) => {
                    emit(events, TransportEvent::RpcResult(LifecycleResult::TurnStart(r))).await;
                    None
                }
                Ok(UiRpcResult::TurnInterrupt(r)) => {
                    emit(events, TransportEvent::RpcResult(LifecycleResult::TurnInterrupt(r))).await;
                    None
                }
                Ok(other) => {
                    log::warn!("transport: lifecycle result unexpected variant: {:?}", other.kind());
                    None
                }
                Err(e) => {
                    log::warn!("transport: decode lifecycle result for {method}: {e:?}");
                    None
                }
            }
        }
        PendingReply::Approval(reply) => {
            let _ = reply.send(
                serde_json::from_value::<ApprovalRespondResult>(result_value)
                    .map_err(|e| RpcError::invalid_params(e.to_string())),
            );
            None
        }
        PendingReply::DiffPreview(reply) => {
            let _ = reply.send(
                serde_json::from_value::<DiffPreviewGetResult>(result_value)
                    .map_err(|e| RpcError::invalid_params(e.to_string())),
            );
            None
        }
        PendingReply::TaskOutput(reply) => {
            let _ = reply.send(
                serde_json::from_value::<TaskOutputReadResult>(result_value)
                    .map_err(|e| RpcError::invalid_params(e.to_string())),
            );
            None
        }
        PendingReply::SessionList => {
            match serde_json::from_value::<octos_ui_protocol::ui_protocol::SessionListResult>(result_value)
            {
                Ok(r) => emit(events, TransportEvent::SessionsListed { sessions: r.sessions }).await,
                Err(e) => log::warn!("transport: decode session/list result: {e}"),
            }
            None
        }
        PendingReply::SessionHydrate { session_id } => {
            // Raw pass-through: the backend decodes `SessionHydrateResult`
            // (it owns the chat-store routing; keeps the transport thin).
            emit(events, TransportEvent::SessionHydrated { session_id, result: result_value }).await;
            None
        }
        PendingReply::Generic(reply) => {
            // Raw pass-through: the caller decodes the method's result type.
            let _ = reply.send(Ok(result_value));
            None
        }
        PendingReply::InternalCapsThenOpen { .. }
        | PendingReply::InternalDeleteThenCapsAndReopen { .. }
        | PendingReply::InternalCapsThenReopen { .. }
        | PendingReply::InternalRollbackHydrate { .. } => None,
    }
}

fn fail_pending(pending: PendingRequest, err: RpcError) {
    match pending.reply {
        PendingReply::Lifecycle => {} // surfaced as TransportEvent::RpcError
        PendingReply::TrackedOpen { .. } => {} // surfaced by the caller with its generation
        PendingReply::Approval(reply) => {
            let _ = reply.send(Err(err));
        }
        PendingReply::DiffPreview(reply) => {
            let _ = reply.send(Err(err));
        }
        PendingReply::TaskOutput(reply) => {
            let _ = reply.send(Err(err));
        }
        // Sidebar hydrate is best-effort; the retry rides the next
        // `session/open` → `CapabilityNegotiated` → `ListSessions` cycle.
        PendingReply::SessionList => {}
        // History hydrate is best-effort too — the user can re-tap the
        // session row; the error already surfaced as a warn.
        PendingReply::SessionHydrate { session_id } => {
            log::warn!("transport: session/hydrate failed for {session_id}: {err:?}");
        }
        PendingReply::Reopen => {
            log::warn!("transport: re-opening a session on the restarted kernel failed: {err:?}");
        }
        PendingReply::Generic(reply) => {
            let _ = reply.send(Err(err));
        }
        PendingReply::InternalCapsThenOpen { orig_pending, .. }
        | PendingReply::InternalDeleteThenCapsAndReopen { orig_pending, .. }
        | PendingReply::InternalCapsThenReopen { orig_pending, .. }
        | PendingReply::InternalRollbackHydrate { orig_pending, .. } => {
            fail_pending(*orig_pending, err);
        }
    }
}

async fn handle_notification(
    method: &str,
    params: Value,
    shared: &mut SharedState,
    events: &mpsc::Sender<TransportEvent>,
) {
    let payload = match UiNotification::from_method_and_params(method, params.clone()) {
        Ok(p) => p,
        Err(_) => {
            // `server/heartbeat` is a periodic keepalive (~20s, empty params)
            // with no app-facing payload — ignore it quietly rather than
            // logging an "unknown notification" warning on every tick.
            if method != "server/heartbeat" {
                log::warn!("transport: unknown notification method '{method}'");
            }
            return;
        }
    };
    if is_ephemeral_method(method) {
        // These are text deltas, not replaceable status snapshots. A fast
        // cached response can outpace mobile rendering. Apply backpressure
        // instead of dropping bytes and corrupting the generated card.
        emit(events, TransportEvent::EphemeralNotification { payload }).await;
        return;
    }
    let cursor = params
        .get("cursor")
        .and_then(|v| serde_json::from_value::<UiCursor>(v.clone()).ok());
    if let Some(c) = cursor.clone() {
        // W08: advance the cursor for THIS notification's session only, so
        // concurrent live sessions don't overwrite each other's replay position.
        if let Some(session) = params
            .get("session_id")
            .and_then(|v| serde_json::from_value::<SessionKey>(v.clone()).ok())
        {
            shared.cursors.set(session, c);
        }
    }
    emit(events, TransportEvent::DurableNotification { payload, cursor }).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ephemeral_helper_only_message_delta() {
        assert!(is_ephemeral_method(methods::MESSAGE_DELTA));
        assert!(!is_ephemeral_method(methods::TOOL_STARTED));
    }

    #[tokio::test]
    async fn slow_consumer_receives_every_text_fragment_in_order() {
        let (tx, mut rx) = mpsc::channel(1);
        let producer = tokio::spawn(async move {
            let mut shared = SharedState::new(None, None);
            for text in ["<card>", "東京", "</card>"] {
                handle_notification(methods::MESSAGE_DELTA, serde_json::json!({
                    "session_id": "_main:test", "turn_id": "00000000-0000-7000-8000-000000000001",
                    "text": text
                }), &mut shared, &tx).await;
            }
        });
        // Deliberately let the producer fill the single-slot queue.
        tokio::task::yield_now().await;
        let mut text = String::new();
        while let Some(event) = rx.recv().await {
            match event {
                TransportEvent::EphemeralNotification { payload: UiNotification::MessageDelta(delta) } => text.push_str(&delta.text),
                other => panic!("unexpected event: {other:?}"),
            }
            tokio::task::yield_now().await;
        }
        producer.await.unwrap();
        assert_eq!(text, "<card>東京</card>");
    }

    /// A generic `Request` rides the same serialize path as the typed
    /// commands: the frame is well-formed JSON-RPC 2.0 with the caller's
    /// method + params, and its reply oneshot is recorded under the frame's id.
    #[tokio::test]
    async fn generic_request_builds_a_jsonrpc_frame_and_registers_its_reply() {
        let mut shared = SharedState::new(None, None);
        let (tx, mut rx) = oneshot::channel::<Result<Value, RpcError>>();
        let out = build_outbound(
            OutboundCommand::Request {
                method: "tool/status/list".to_owned(),
                params: serde_json::json!({"session_id": "_main:test", "profile_id": "p"}),
                reply: tx,
            },
            &mut shared,
        );
        let Outbound::Send { id, frame, pending } = out else {
            panic!("expected Outbound::Send");
        };
        let parsed: Value = serde_json::from_str(&frame).expect("frame is JSON");
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["id"], id.as_str());
        assert_eq!(parsed["method"], "tool/status/list");
        assert_eq!(parsed["params"]["session_id"], "_main:test");
        let pending = pending.expect("a generic request records a pending reply");
        assert_eq!(pending.method, "tool/status/list");

        // Delivery: a server result reaches the caller's oneshot verbatim.
        let value = serde_json::json!({"tools": []});
        let _ = handle_response(pending, value.clone(), &mpsc::channel(1).0, &mut ConnectionState::Live).await;
        assert_eq!(rx.try_recv().expect("reply sent").expect("ok"), value);
    }

    /// Record `cmd` as sent (as the ws / kernel loops do) and return its id.
    fn sent(cmd: OutboundCommand, shared: &mut SharedState) -> String {
        let Outbound::Send { id, pending, .. } = build_outbound(cmd, shared) else {
            panic!("expected Outbound::Send");
        };
        shared.pending.insert(id.clone(), pending.expect("a reply is awaited"));
        id.as_str().to_owned()
    }

    fn tracked_open(session: &str, generation: u64) -> OutboundCommand {
        OutboundCommand::OpenSessionTracked {
            params: octos_ui_protocol::ui_protocol::SessionOpenParams {
                session_id: SessionKey(session.to_owned()),
                session_ref: None,
                work_mode: None,
                topic: None,
                profile_id: None,
                cwd: None,
                sandbox: None,
                after: None,
                client_commands: None,
            },
            generation,
        }
    }

    #[tokio::test]
    async fn tracked_open_errors_keep_their_request_scope_when_replies_reverse() {
        let mut shared = SharedState::new(None, None);
        let a = sent(tracked_open("p:api:a", 11), &mut shared);
        let b = sent(tracked_open("p:api:b", 12), &mut shared);
        let (tx, mut rx) = mpsc::channel(4);
        let mut state = ConnectionState::Live;
        for id in [b, a] {
            let frame = serde_json::json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32603, "message": "synthetic refusal"}}).to_string();
            handle_inbound_text(&frame, &mut shared, &tx, &mut state).await;
        }
        for (want_session, want_generation) in [("p:api:b", 12), ("p:api:a", 11)] {
            match rx.recv().await.expect("tracked error") {
                TransportEvent::SessionOpenTrackedError { session_id, generation, error } => {
                    assert_eq!((session_id.as_str(), generation), (want_session, want_generation));
                    assert_eq!(error.message, "synthetic refusal");
                }
                other => panic!("unexpected event: {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn kernel_reset_fails_the_specific_tracked_open() {
        let mut shared = SharedState::new(None, None);
        sent(tracked_open("p:api:retry", 23), &mut shared);
        let (tx, mut rx) = mpsc::channel(4);
        fail_all_pending(&mut shared, &tx, RpcError::new(-32000, "synthetic reset")).await;
        match rx.recv().await.expect("tracked reset") {
            TransportEvent::SessionOpenTrackedError { session_id, generation, error } => {
                assert_eq!((session_id.as_str(), generation), ("p:api:retry", 23));
                assert_eq!(error.message, "synthetic reset");
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    fn hydrate_reply(id: &str, session: &str, seq: u64) -> String {
        serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {
            "session_id": session, "cursor": {"stream": session, "seq": seq}, "messages": []
        }})
        .to_string()
    }

    fn envelope(session: &str, seq: u64) -> String {
        serde_json::json!({"jsonrpc": "2.0", "method": "projection/envelope", "params": {
            "session_id": session, "thread_id": "01920000-0000-7000-8000-000000000001",
            "turn_id": "01920000-0000-7000-8000-000000000001", "seq": seq,
            "cursor": {"stream": session, "seq": seq},
            "payload": {"type": "assistant_delta", "data": {"text": "x", "assistant_segment_id": "s"}}
        }})
        .to_string()
    }

    /// What the consumer saw, in order: `reply <session>` for a history
    /// reply, `error <method>` for an error reply, `listed` / `turn` for the
    /// typed replies, `n<seq>` for a notification.
    fn label(evt: &TransportEvent) -> String {
        match evt {
            TransportEvent::SessionHydrated { session_id, .. } => format!("reply {session_id}"),
            TransportEvent::RpcError { method, .. } => format!("error {method}"),
            TransportEvent::SessionsListed { .. } => "listed".to_owned(),
            TransportEvent::RpcResult(LifecycleResult::TurnStart(_)) => "turn".to_owned(),
            TransportEvent::DurableNotification { cursor, .. } => {
                format!("n{}", cursor.as_ref().map(|c| c.seq).unwrap_or_default())
            }
            other => format!("{other:?}"),
        }
    }

    /// A server reply that finds the event channel full WAITS for room — it
    /// is never dropped. (Before: `try_emit` dropped it with a warning, and a
    /// consumer counting its history reads stayed one read behind for good.)
    #[tokio::test]
    async fn a_reply_that_finds_the_event_channel_full_waits_and_is_never_dropped() {
        let (tx, mut rx) = mpsc::channel(1);
        // The consumer has not taken the last event yet: the channel is full.
        tx.send(TransportEvent::ConnectionState(ConnectionState::Live)).await.unwrap();
        let mut shared = SharedState::new(None, None);
        let id = sent(OutboundCommand::HydrateSession { session_id: "p:api:b".into() }, &mut shared);
        let frame = hydrate_reply(&id, "p:api:b", 3);
        let reader = tokio::spawn(async move {
            let mut state = ConnectionState::Live;
            handle_inbound_text(&frame, &mut shared, &tx, &mut state).await;
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let mut seen = Vec::new();
        while let Some(evt) = rx.recv().await {
            seen.push(label(&evt));
        }
        reader.await.unwrap();
        assert_eq!(seen, vec!["ConnectionState(Live)".to_owned(), "reply p:api:b".to_owned()], "the reply was dropped");
    }

    /// Replies of every kind — history reads for three Sessions, an error
    /// reply, a typed `session/list` and `turn/start` result — arrive through
    /// a one-slot channel and a slow consumer interleaved with notifications,
    /// all of them, in the order the server sent them.
    #[tokio::test]
    async fn every_reply_arrives_in_order_through_a_full_channel() {
        let (tx, mut rx) = mpsc::channel(1);
        let mut shared = SharedState::new(None, None);
        let h1 = sent(OutboundCommand::HydrateSession { session_id: "p:api:a".into() }, &mut shared);
        let h2 = sent(OutboundCommand::HydrateSession { session_id: "p:api:b".into() }, &mut shared);
        let h3 = sent(OutboundCommand::HydrateSession { session_id: "p:api:c".into() }, &mut shared);
        let h4 = sent(OutboundCommand::HydrateSession { session_id: "p:api:d".into() }, &mut shared);
        let ls = sent(OutboundCommand::ListSessions, &mut shared);
        let ts = sent(
            OutboundCommand::StartTurn(serde_json::from_value(serde_json::json!({
                "session_id": "p:api:a", "turn_id": "01920000-0000-7000-8000-000000000002",
                "input": [{"kind": "text", "text": "go"}]
            })).expect("turn/start params")),
            &mut shared,
        );
        let mut frames = Vec::new();
        let mut want = Vec::new();
        for n in 1..=5 {
            frames.push(envelope("p:api:a", n));
            want.push(format!("n{n}"));
        }
        frames.push(hydrate_reply(&h1, "p:api:a", 5));
        want.push("reply p:api:a".to_owned());
        for n in 6..=8 {
            frames.push(envelope("p:api:a", n));
            want.push(format!("n{n}"));
        }
        frames.push(hydrate_reply(&h2, "p:api:b", 1));
        want.push("reply p:api:b".to_owned());
        frames.push(serde_json::json!({"jsonrpc": "2.0", "id": h3, "error": {"code": -32603, "message": "busy"}}).to_string());
        want.push("error session/hydrate".to_owned());
        frames.push(serde_json::json!({"jsonrpc": "2.0", "id": ls, "result": {"sessions": []}}).to_string());
        want.push("listed".to_owned());
        frames.push(envelope("p:api:a", 9));
        want.push("n9".to_owned());
        frames.push(serde_json::json!({"jsonrpc": "2.0", "id": ts, "result": {"accepted": true}}).to_string());
        want.push("turn".to_owned());
        frames.push(hydrate_reply(&h4, "p:api:d", 2));
        want.push("reply p:api:d".to_owned());
        let reader = tokio::spawn(async move {
            let mut state = ConnectionState::Live;
            for f in frames {
                handle_inbound_text(&f, &mut shared, &tx, &mut state).await;
            }
        });
        let mut seen = Vec::new();
        while let Some(evt) = rx.recv().await {
            seen.push(label(&evt));
            // A slow consumer (a busy UI thread).
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        reader.await.unwrap();
        assert_eq!(seen, want, "every reply, in the server's order");
    }

    /// An RPC error on a generic request reaches the caller's oneshot as an
    /// `Err`, not as an event.
    #[test]
    fn generic_request_error_reaches_the_caller() {
        let mut shared = SharedState::new(None, None);
        let (tx, mut rx) = oneshot::channel::<Result<Value, RpcError>>();
        let out = build_outbound(
            OutboundCommand::Request {
                method: "does/not/exist".to_owned(),
                params: Value::Null,
                reply: tx,
            },
            &mut shared,
        );
        let Outbound::Send { pending, .. } = out else {
            panic!("expected Outbound::Send");
        };
        let err = RpcError { code: -32601, message: "method not found".to_owned(), data: None };
        fail_pending(pending.expect("pending"), err.clone());
        let got = rx.try_recv().expect("reply sent");
        assert_eq!(got.expect_err("an error reply").message, "method not found");
    }

    #[tokio::test]
    async fn v2_capabilities_upgrades_connection_and_chains_rollback_hydrate() {
        let mut shared = SharedState::new(None, None);
        let (tx, _rx) = mpsc::channel(8);
        let mut state = ConnectionState::Handshaking;

        let (caps_tx, mut caps_rx) = oneshot::channel();
        let caps_id = sent(
            OutboundCommand::Request {
                method: methods::CONFIG_CAPABILITIES_LIST.to_owned(),
                params: serde_json::json!({}),
                reply: caps_tx,
            },
            &mut shared,
        );
        let caps_frame = serde_json::json!({
            "jsonrpc": "2.0",
            "id": caps_id,
            "result": {
                "capabilities": {
                    "protocol": "octos-ui/v2",
                    "schema_version": 2,
                    "supported_methods": ["session/open", "session/hydrate", "session/rollback", "skill/list"],
                    "supported_notifications": ["turn/started", "message/delta"],
                    "supported_features": ["approval.typed.v1", "session.workspace_cwd.v1"]
                }
            }
        })
        .to_string();
        let out = handle_inbound_text(&caps_frame, &mut shared, &tx, &mut state).await;
        assert!(out.follow_ups.is_empty());
        assert!(matches!(shared.protocol, Protocol::V2(_)));
        let caps_val = caps_rx.try_recv().unwrap().unwrap();
        let features = caps_val["capabilities"]["supported_features"].as_array().unwrap();
        assert!(features.iter().any(|v| v == "projection.envelope.v2"));

        // Hydrate so user_msg_seqs = [1, 3] is recorded.
        let (hyd_tx, mut hyd_rx) = oneshot::channel();
        let hyd_id = sent(
            OutboundCommand::Request {
                method: methods::SESSION_HYDRATE.to_owned(),
                params: serde_json::json!({ "session_id": "local:api:ses_1" }),
                reply: hyd_tx,
            },
            &mut shared,
        );
        let hyd_frame = serde_json::json!({
            "jsonrpc": "2.0",
            "id": hyd_id,
            "result": {
                "session": { "session_id": "ses_1", "profile_id": "local", "workspace_root": "/repo" },
                "messages": [
                    { "seq": 1, "role": "user", "content": "one" },
                    { "seq": 2, "role": "assistant", "content": "a1" },
                    { "seq": 3, "role": "user", "content": "two" },
                    { "seq": 4, "role": "assistant", "content": "a2" }
                ]
            }
        })
        .to_string();
        handle_inbound_text(&hyd_frame, &mut shared, &tx, &mut state).await;
        let _ = hyd_rx.try_recv().unwrap().unwrap();

        // Rollback 1 turn -> wire request sends to_seq=2, reply chains internal hydrate.
        let (rb_tx, mut rb_rx) = oneshot::channel();
        let Outbound::Send { id: rb_id, frame: rb_req_frame, pending: rb_pending } = build_outbound(
            OutboundCommand::Request {
                method: "session/rollback".to_owned(),
                params: serde_json::json!({ "session_id": "local:api:ses_1", "num_turns": 1 }),
                reply: rb_tx,
            },
            &mut shared,
        ) else {
            panic!("expected Outbound::Send");
        };
        let rb_req_json: Value = serde_json::from_str(&rb_req_frame).unwrap();
        assert_eq!(rb_req_json["params"]["session_id"], "ses_1");
        assert_eq!(rb_req_json["params"]["to_seq"], 2);
        shared.pending.insert(rb_id.clone(), rb_pending.unwrap());

        let rb_reply = serde_json::json!({
            "jsonrpc": "2.0",
            "id": rb_id.as_str(),
            "result": { "ok": true }
        })
        .to_string();
        let rb_out = handle_inbound_text(&rb_reply, &mut shared, &tx, &mut state).await;
        assert_eq!(rb_out.follow_ups.len(), 1);
        let (fu_id, fu_frame, fu_pending) = rb_out.follow_ups.into_iter().next().unwrap();
        let fu_json: Value = serde_json::from_str(&fu_frame).unwrap();
        assert_eq!(fu_json["method"], "session/hydrate");
        assert_eq!(fu_json["params"]["session_id"], "ses_1");
        shared.pending.insert(fu_id.clone(), fu_pending);

        let fu_reply = serde_json::json!({
            "jsonrpc": "2.0",
            "id": fu_id.as_str(),
            "result": {
                "session": { "session_id": "ses_1", "profile_id": "local", "workspace_root": "/repo" },
                "messages": [
                    { "seq": 1, "role": "user", "content": "one" },
                    { "seq": 2, "role": "assistant", "content": "a1" }
                ]
            }
        })
        .to_string();
        handle_inbound_text(&fu_reply, &mut shared, &tx, &mut state).await;

        let rb_val = rb_rx.try_recv().unwrap().unwrap();
        let decoded: octos_ui_protocol::ui_protocol::SessionRollbackResult =
            serde_json::from_value(rb_val).expect("valid SessionRollbackResult");
        assert_eq!(decoded.dropped_turns, 1);
        assert_eq!(decoded.thread.session_id.0, "local:api:ses_1");
        assert_eq!(decoded.thread.messages.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn v2_autodetect_on_session_open_recovers_cwd_and_fetches_capabilities() {
        let mut shared = SharedState::new(None, None);
        let (tx, mut rx) = mpsc::channel(8);
        let mut state = ConnectionState::Handshaking;

        let open_id = sent(
            OutboundCommand::OpenSessionTracked {
                params: octos_ui_protocol::ui_protocol::SessionOpenParams {
                    session_id: SessionKey("local:api:s1".into()),
                    session_ref: None,
                    work_mode: None,
                    topic: None,
                    profile_id: Some("local".into()),
                    cwd: Some("/wanted/repo".into()),
                    sandbox: None,
                    after: None,
                    client_commands: None,
                },
                generation: 7,
            },
            &mut shared,
        );

        // V2 server created the session with its default workspace because v1 sent `cwd`.
        let first_reply = serde_json::json!({
            "jsonrpc": "2.0",
            "id": open_id,
            "result": {
                "session": {
                    "session_id": "local:api:s1",
                    "profile_id": "local",
                    "workspace_root": "/server/default"
                },
                "created": true
            }
        })
        .to_string();
        let out1 = handle_inbound_text(&first_reply, &mut shared, &tx, &mut state).await;
        assert!(matches!(shared.protocol, Protocol::V2(_)));
        assert_eq!(out1.follow_ups.len(), 1);
        let (del_id, del_frame, del_pending) = out1.follow_ups.into_iter().next().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&del_frame).unwrap()["method"], "session/delete");
        shared.pending.insert(del_id.clone(), del_pending);

        // Delete completes -> triggers config/capabilities/list.
        let del_reply = serde_json::json!({"jsonrpc":"2.0","id":del_id.as_str(),"result":{"ok":true}}).to_string();
        let out2 = handle_inbound_text(&del_reply, &mut shared, &tx, &mut state).await;
        assert_eq!(out2.follow_ups.len(), 1);
        let (caps_id, caps_frame, caps_pending) = out2.follow_ups.into_iter().next().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&caps_frame).unwrap()["method"],
            "config/capabilities/list"
        );
        shared.pending.insert(caps_id.clone(), caps_pending);

        // Caps complete -> triggers corrective session/open with workspace_root = /wanted/repo.
        let caps_reply = serde_json::json!({
            "jsonrpc": "2.0",
            "id": caps_id.as_str(),
            "result": {
                "capabilities": {
                    "protocol": "octos-ui/v2",
                    "schema_version": 2,
                    "supported_methods": ["session/open", "session/hydrate"],
                    "supported_notifications": [],
                    "supported_features": ["approval.typed.v1", "session.workspace_cwd.v1"]
                }
            }
        })
        .to_string();
        let out3 = handle_inbound_text(&caps_reply, &mut shared, &tx, &mut state).await;
        assert_eq!(out3.follow_ups.len(), 1);
        let (reopen_id, reopen_frame, reopen_pending) = out3.follow_ups.into_iter().next().unwrap();
        let reopen_json: Value = serde_json::from_str(&reopen_frame).unwrap();
        assert_eq!(reopen_json["method"], "session/open");
        assert_eq!(reopen_json["params"]["workspace_root"], "/wanted/repo");
        shared.pending.insert(reopen_id.clone(), reopen_pending);

        // Corrective open completes -> original TrackedOpen event arrives with capabilities + workspace!
        let reopen_reply = serde_json::json!({
            "jsonrpc": "2.0",
            "id": reopen_id.as_str(),
            "result": {
                "session": {
                    "session_id": "local:api:s1",
                    "profile_id": "local",
                    "workspace_root": "/wanted/repo"
                },
                "created": true
            }
        })
        .to_string();
        let out4 = handle_inbound_text(&reopen_reply, &mut shared, &tx, &mut state).await;
        assert_eq!(out4.state, Some(ConnectionState::Live));
        match rx.recv().await.expect("tracked open event") {
            TransportEvent::SessionOpenTracked { session_id, generation, result, capabilities } => {
                assert_eq!(session_id, "local:api:s1");
                assert_eq!(generation, 7);
                assert_eq!(result.opened.workspace_root.as_deref(), Some("/wanted/repo"));
                assert!(capabilities.typed_approvals);
                assert!(capabilities.session_workspace_cwd);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn v2_auth_expired_jsonrpc_error_sets_auth_expired_flag() {
        let mut shared = SharedState::new(None, None);
        let (tx, _rx) = mpsc::channel(4);
        let mut state = ConnectionState::Handshaking;
        let (req_tx, _req_rx) = oneshot::channel();
        let id = sent(
            OutboundCommand::Request {
                method: "config/capabilities/list".to_owned(),
                params: serde_json::json!({}),
                reply: req_tx,
            },
            &mut shared,
        );
        let err_frame = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32003, "message": "authentication session expired or revoked" }
        })
        .to_string();
        let out = handle_inbound_text(&err_frame, &mut shared, &tx, &mut state).await;
        assert!(out.auth_expired);
    }
}
