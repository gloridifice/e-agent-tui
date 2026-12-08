use std::{
    io::{self, BufRead, Write},
    time::Duration,
};

use e_codex::CodexFactory;
use e_runtime::{
    agent::{
        AgentStatus, CatalogEvent, InteractionEvent, ModelSelection, SessionEvent, TimelineEvent,
        TimelineFact,
    },
    *,
};
use serde_json::{json, Value};

const MCP_URL: &str = "http://127.0.0.1:12345/mcp";

fn host_mcp() -> HostMcpServer {
    HostMcpServer {
        name: "e-agent".into(),
        url: MCP_URL.into(),
        bearer_token: "fixture-token".into(),
    }
}

const BINDING: Binding = Binding {
    instance: 4,
    epoch: 8,
};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("app-server") {
        server();
    } else {
        lifecycle().await;
        continuation_and_policy().await;
        parent_context().await;
    }
}

fn launch() -> LaunchRequest {
    LaunchRequest {
        binding: BINDING,
        cwd: std::env::current_dir().unwrap(),
        continuation: None,
        initial_route: None,
        policy: LaunchPolicy::NativeDefault,
        host_tools: vec![],
        host_mcp: None,
        system_guidance: Vec::new(),
    }
}

fn factory() -> CodexFactory {
    CodexFactory::new(std::env::current_exe().unwrap()).with_approval_review()
}

async fn next(runtime: &mut RuntimeHandle) -> RuntimeEvent {
    let event = tokio::time::timeout(Duration::from_secs(8), runtime.recv())
        .await
        .expect("fixture event timeout")
        .expect("fixture worker closed");
    assert_eq!(event.binding, BINDING);
    event
}

async fn until(
    runtime: &mut RuntimeHandle,
    accepts: impl Fn(&RuntimeEvent) -> bool,
) -> RuntimeEvent {
    loop {
        let event = next(runtime).await;
        if accepts(&event) {
            return event;
        }
        assert!(
            !matches!(event.kind, RuntimeEventKind::Error(_)),
            "unexpected error: {event:?}"
        );
    }
}

async fn send(runtime: &RuntimeHandle, op: u64, command: impl Into<RuntimeCommand>) {
    runtime
        .command_sender()
        .send(CommandEnvelope {
            operation: OperationId(op),
            command: command.into(),
        })
        .await
        .unwrap();
}

async fn agent(runtime: &RuntimeHandle, op: u64, command: AgentRequest) {
    send(runtime, op, RuntimeCommand::Agent(command)).await;
}

async fn input(runtime: &RuntimeHandle, op: u64, text: &str) {
    agent(
        runtime,
        op,
        AgentRequest::Input {
            prompt: PromptInput::text(text),
        },
    )
    .await;
}

async fn approval(
    runtime: &mut RuntimeHandle,
    action: ApprovalAction,
    detail: &str,
) -> ApprovalKey {
    let event = until(runtime, |event| {
        matches!(
            event.kind,
            RuntimeEventKind::Agent(AgentEvent::Interaction(InteractionEvent::Approval { .. }))
        )
    })
    .await;
    let RuntimeEventKind::Agent(AgentEvent::Interaction(InteractionEvent::Approval {
        review: Some(review),
        ..
    })) = event.kind
    else {
        panic!("missing full review");
    };
    assert_eq!(review.key.binding, BINDING);
    assert_eq!(review.action, action);
    assert!(
        review.fields.iter().any(|f| f.value.contains(detail)),
        "incomplete review: {review:?}"
    );
    review.key
}

async fn withdrawn(runtime: &mut RuntimeHandle, expected: &ApprovalKey) {
    until(runtime, |e| matches!(&e.kind, RuntimeEventKind::Agent(AgentEvent::Interaction(InteractionEvent::ApprovalWithdrawn { key })) if key == expected)).await;
}

async fn lifecycle() {
    let mut runtime = factory().open(launch()).unwrap();
    until(&mut runtime, |e| matches!(&e.kind, RuntimeEventKind::Agent(AgentEvent::Catalog(CatalogEvent::Models { providers, .. })) if providers[0].models[0].id == "fixture-model")).await;
    until(&mut runtime, |e| matches!(&e.kind, RuntimeEventKind::Continuation(c) if c.source_id == "thread" && c.resume_ref == "thread")).await;
    until(&mut runtime, |e| matches!(&e.kind, RuntimeEventKind::Ready(c) if matches!(c.approvals, Support::Available { .. }) && !matches!(c.host_tools, Support::Available { .. }))).await;
    input(&runtime, 1, "fixture-reject").await;
    until(&mut runtime, |e| e.operation == Some(OperationId(1)) && matches!(&e.kind, RuntimeEventKind::Error(error) if error.kind == RuntimeErrorKind::Rejected)).await;
    let interrupt_gate =
        std::env::temp_dir().join(format!("e-codex-interrupt-{}.ready", std::process::id()));
    assert!(!interrupt_gate.exists());
    input(
        &runtime,
        2,
        &format!("fixture-full|{}", interrupt_gate.display()),
    )
    .await;
    until(&mut runtime, |e| e.operation == Some(OperationId(2)) && matches!(&e.kind, RuntimeEventKind::Agent(AgentEvent::Timeline(TimelineEvent::Append(r))) if matches!(&r.fact, TimelineFact::AssistantChunk { text, .. } if text == "Codex fixture stream"))).await;

    let command = approval(&mut runtime, ApprovalAction::Command, "tail-sentinel").await;
    let mut stale = command.clone();
    stale.binding.epoch -= 1;
    agent(
        &runtime,
        3,
        AgentRequest::DecideApproval {
            key: stale,
            decision: ApprovalDecision::Approve,
        },
    )
    .await;
    until(&mut runtime, |e| e.operation == Some(OperationId(3)) && matches!(&e.kind, RuntimeEventKind::Error(error) if error.kind == RuntimeErrorKind::Rejected)).await;
    agent(
        &runtime,
        4,
        AgentRequest::DecideApproval {
            key: command.clone(),
            decision: ApprovalDecision::Approve,
        },
    )
    .await;
    withdrawn(&mut runtime, &command).await;
    until(&mut runtime, |e| matches!(&e.kind, RuntimeEventKind::Agent(AgentEvent::Timeline(TimelineEvent::Append(r))) if matches!(&r.fact, TimelineFact::ToolResult { activity_id, output, .. } if activity_id == "turn:cmd" && output == "fixture-only result"))).await;
    let file = approval(&mut runtime, ApprovalAction::FileChange, "+new-content").await;
    agent(
        &runtime,
        5,
        AgentRequest::DecideApproval {
            key: file.clone(),
            decision: ApprovalDecision::Deny,
        },
    )
    .await;
    withdrawn(&mut runtime, &file).await;
    let permission = approval(
        &mut runtime,
        ApprovalAction::Permission,
        "Enable network access",
    )
    .await;
    agent(
        &runtime,
        6,
        AgentRequest::DecideApproval {
            key: permission.clone(),
            decision: ApprovalDecision::Approve,
        },
    )
    .await;
    withdrawn(&mut runtime, &permission).await;
    let cancelled = approval(&mut runtime, ApprovalAction::Command, "withdraw-me").await;
    withdrawn(&mut runtime, &cancelled).await;
    agent(
        &runtime,
        7,
        AgentRequest::DecideApproval {
            key: cancelled,
            decision: ApprovalDecision::Approve,
        },
    )
    .await;
    until(&mut runtime, |e| e.operation == Some(OperationId(7)) && matches!(&e.kind, RuntimeEventKind::Error(error) if error.kind == RuntimeErrorKind::Rejected)).await;
    agent(&runtime, 8, AgentRequest::Interrupt).await;
    input(&runtime, 9, "must-not-be-sent").await;
    until(&mut runtime, |e| {
        assert!(!matches!(&e.kind, RuntimeEventKind::Agent(AgentEvent::Session(SessionEvent::Status(AgentStatus::Idle)))));
        e.operation == Some(OperationId(9)) && matches!(&e.kind, RuntimeEventKind::Error(error) if error.kind == RuntimeErrorKind::Rejected)
    }).await;
    std::fs::write(&interrupt_gate, []).unwrap();
    until(&mut runtime, |e| {
        e.operation == Some(OperationId(2))
            && matches!(
                &e.kind,
                RuntimeEventKind::Agent(AgentEvent::Interaction(
                    InteractionEvent::PromptSettlement {
                        confirmed: true,
                        ..
                    }
                ))
            )
    })
    .await;
    send(
        &runtime,
        10,
        RuntimeCommand::ExportHistory(HistoryExportRequest {
            max_turns: 1,
            max_items: 2,
            max_text_bytes: 48,
        }),
    )
    .await;
    let export = until(&mut runtime, |e| {
        matches!(e.kind, RuntimeEventKind::HistoryExport(_))
    })
    .await;
    assert_eq!(export.operation, Some(OperationId(10)));
    let RuntimeEventKind::HistoryExport(export) = export.kind else {
        unreachable!()
    };
    assert_eq!(export.source_id, "thread");
    assert_eq!(export.head_turn.as_deref(), Some("history-turn"));
    assert_eq!(export.items.len(), 1);
    assert_eq!(export.items[0].item_id, "answer");
    assert!(
        matches!(&export.items[0].content, HistoryContent::Assistant(text) if text == "final text")
    );
    assert!(export.omissions.contains(&HistoryOmission::Limit));
    assert!(export
        .omissions
        .contains(&HistoryOmission::NonTextOrPrivateItem));
    std::fs::remove_file(interrupt_gate).unwrap();
    input(&runtime, 11, "fixture-uncertain").await;
    until(&mut runtime, |e| matches!(&e.kind, RuntimeEventKind::Error(err) if err.kind == RuntimeErrorKind::Uncertain)).await;
    assert!(runtime.shutdown().await.is_err());
}

async fn parent_context() {
    for source in [None, Some("saved"), Some("restricted")] {
        let mut request = launch();
        request.policy = LaunchPolicy::FullAccess;
        request.host_mcp = Some(host_mcp());
        request.system_guidance = vec!["é".repeat(2_000), "Second instruction".into()];
        request.initial_route = Some(ModelSelection {
            provider: "test".into(),
            model: "fixture-parent".into(),
            reasoning_effort: None,
        });
        if let Some(source) = source {
            request.continuation = Some(NativeContinuation {
                backend: BackendId::Codex,
                source_id: source.into(),
                resume_ref: source.into(),
            });
        }
        let mut runtime = factory().open(request).unwrap();
        if source == Some("restricted") {
            let event = next(&mut runtime).await;
            assert!(matches!(&event.kind, RuntimeEventKind::Error(error)
                if error.kind == RuntimeErrorKind::Rejected
                    && error.message.contains("did not confirm full access")));
            assert!(runtime.shutdown().await.is_err());
            continue;
        }
        until(&mut runtime, |e| {
            matches!(e.kind, RuntimeEventKind::Ready(_))
        })
        .await;
        input(&runtime, 21, "fixture-parent").await;
        until(&mut runtime, |e| {
            e.operation == Some(OperationId(21))
                && matches!(
                    e.kind,
                    RuntimeEventKind::Agent(AgentEvent::Interaction(
                        InteractionEvent::PromptSettlement {
                            confirmed: true,
                            ..
                        }
                    ))
                )
        })
        .await;
        runtime.shutdown().await.unwrap();
    }
}

async fn continuation_and_policy() {
    for source in ["saved", "wrong-before", "wrong-after", "wrong-recheck"] {
        let mut request = launch();
        request.continuation = Some(NativeContinuation {
            backend: BackendId::Codex,
            resume_ref: source.into(),
            source_id: source.into(),
        });
        let mut runtime = factory().open(request).unwrap();
        if source == "saved" {
            until(
                &mut runtime,
                |e| matches!(&e.kind, RuntimeEventKind::Continuation(c) if c.source_id == "saved"),
            )
            .await;
            until(&mut runtime, |e| {
                matches!(e.kind, RuntimeEventKind::Ready(_))
            })
            .await;
            runtime.shutdown().await.unwrap();
        } else {
            let event = next(&mut runtime).await;
            assert!(
                matches!(event.kind, RuntimeEventKind::Error(error) if error.kind == RuntimeErrorKind::Rejected)
            );
            assert!(runtime.shutdown().await.is_err());
        }
    }
    for sandbox in [SandboxMode::ReadOnly, SandboxMode::WorkspaceWrite] {
        let mut request = launch();
        let boundary = LaunchBoundary {
            workspace: request.cwd.clone(),
            readable_roots: ReadableRoots::NativeAmbient,
            sandbox,
            approval_ceiling: ApprovalCeiling::Never,
        };
        let mut broad = boundary.clone();
        broad.approval_ceiling = ApprovalCeiling::AskOnce;
        request.policy = LaunchPolicy::ConstrainedChild {
            requested: broad,
            parent: boundary.clone(),
        };
        assert!(
            matches!(factory().open(request.clone()), Err(e) if e.kind == RuntimeErrorKind::Rejected)
        );
        let mut limited = boundary.clone();
        limited.readable_roots = ReadableRoots::Only(vec![request.cwd.clone()]);
        request.policy = LaunchPolicy::ConstrainedChild {
            requested: limited,
            parent: boundary.clone(),
        };
        assert!(
            matches!(factory().open(request.clone()), Err(e) if e.kind == RuntimeErrorKind::Unsupported)
        );
        request.policy = LaunchPolicy::ConstrainedChild {
            requested: boundary.clone(),
            parent: boundary,
        };
        if sandbox == SandboxMode::ReadOnly {
            let mut with_mcp = request.clone();
            with_mcp.host_mcp = Some(host_mcp());
            assert!(
                matches!(factory().open(with_mcp), Err(e) if e.kind == RuntimeErrorKind::Rejected)
            );
            let mut with_guidance = request.clone();
            with_guidance.system_guidance = vec!["Parent-only instructions".into()];
            assert!(
                matches!(factory().open(with_guidance), Err(e) if e.kind == RuntimeErrorKind::Rejected)
            );
            let mut widened = request.clone();
            widened.initial_route = Some(ModelSelection {
                provider: "test".into(),
                model: "fixture-widened-sandbox".into(),
                reasoning_effort: None,
            });
            let mut runtime = factory().open(widened).unwrap();
            let event = next(&mut runtime).await;
            assert!(
                matches!(&event.kind, RuntimeEventKind::Error(error)
                    if error.kind == RuntimeErrorKind::Rejected
                        && error.message.contains("did not confirm the constrained sandbox")),
                "widened sandbox must be rejected before attachment: {event:?}"
            );
            assert!(runtime.shutdown().await.is_err());
        }
        let mut runtime = factory().open(request).unwrap();
        until(&mut runtime, |e| matches!(&e.kind, RuntimeEventKind::Ready(c) if c.history_export == Support::Unsupported)).await;
        input(&runtime, 20, "fixture-child").await;
        until(&mut runtime, |e| {
            matches!(
                &e.kind,
                RuntimeEventKind::Agent(AgentEvent::Interaction(
                    InteractionEvent::PromptSettlement {
                        confirmed: true,
                        ..
                    }
                ))
            )
        })
        .await;
        runtime.shutdown().await.unwrap();
    }
}

fn emit(value: Value) {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{value}").unwrap();
    stdout.flush().unwrap();
}

fn notify(method: &str, params: Value) {
    emit(json!({"method":method,"params":params}));
}
fn reply(id: &Value, result: Value) {
    emit(json!({"id":id,"result":result}));
}
fn turn(status: &str) -> Value {
    json!({"id":"turn","status":status,"items":[]})
}
fn scoped(thread: &str, status: &str) -> Value {
    json!({"threadId":thread,"turn":turn(status)})
}
fn command_review(id: i32, cwd: &str, command: &str) {
    let item = if id == 100 { "cmd" } else { "late-cmd" };
    emit(
        json!({"id":id,"method":"item/commandExecution/requestApproval","params":{"threadId":"thread","turnId":"turn","itemId":item,"cwd":cwd,"command":command,"reason":"Fixture-only request; no command executes"}}),
    );
}
fn mark(label: &str) {
    if let Some(path) = std::env::var_os("EAGENT_WAVE2_SMOKE_LOG") {
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(log, "{label}").unwrap();
    }
}

fn server() {
    mark("spawned");
    let cwd = std::env::current_dir()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let mut thread = "thread".to_owned();
    let mut child = None;
    let mut initialized = false;
    let mut interrupt_gate = None;
    for line in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let p = &msg["params"];
        let id = &msg["id"];
        match msg["method"].as_str() {
            Some("initialize") => reply(id, json!({"userAgent":"codex-fixture"})),
            Some("initialized") => initialized = true,
            Some("thread/read") => {
                let source = p["threadId"].as_str().unwrap();
                let wrong =
                    source == "wrong-before" || (source == "wrong-recheck" && thread == source);
                let reported = if wrong {
                    format!("{cwd}/wrong")
                } else {
                    cwd.clone()
                };
                assert_eq!(p["includeTurns"], false);
                reply(
                    id,
                    json!({"thread":{"id":source,"cwd":reported,"preview":"","createdAt":0,"status":{"type":"idle"}}}),
                );
            }
            Some("thread/start" | "thread/resume") => {
                assert!(initialized);
                if let Some(source) = p["threadId"].as_str() {
                    assert_ne!(
                        source, "wrong-before",
                        "resume must not precede workspace verification"
                    );
                    assert_eq!(p["excludeTurns"], true);
                    thread = source.into();
                } else {
                    assert_eq!(p["cwd"], cwd);
                }
                let mut response = json!({"cwd":cwd,"model":"fixture-model","modelProvider":"test","thread":{"id":thread,"cwd":cwd,"preview":"","createdAt":0,"status":{"type":"idle"}}});
                if p["model"] == "fixture-parent" {
                    assert_eq!(
                        p["config"]["mcp_servers.e-agent"],
                        json!({
                            "url": MCP_URL, "tool_timeout_sec": 30,
                            "http_headers": {"Authorization":"Bearer fixture-token"},
                            "omit_tools_from": ["code_mode", "deferred"]
                        })
                    );
                    response["model"] = p["model"].clone();
                } else {
                    assert!(p["config"].get("mcp_servers.e-agent").is_none());
                }
                if thread == "wrong-after" {
                    response["thread"]["cwd"] = json!(format!("{cwd}/wrong"));
                }
                if p["model"] == "fixture-parent" {
                    assert_eq!(p["sandbox"], "danger-full-access");
                    assert_eq!(p["approvalPolicy"], "never");
                    assert!(p.get("ephemeral").is_none());
                    response["approvalPolicy"] = json!("never");
                    response["sandbox"] = if thread == "restricted" {
                        json!({"type":"readOnly"})
                    } else {
                        json!({"type":"dangerFullAccess"})
                    };
                } else if let Some(sandbox) = p["sandbox"].as_str() {
                    assert_eq!(p["approvalPolicy"], "never");
                    assert_eq!(p["ephemeral"], true);
                    child = Some(sandbox.to_owned());
                    response["approvalPolicy"] = json!("never");
                    response["sandbox"] = if p["model"] == "fixture-widened-sandbox" {
                        assert_eq!(sandbox, "read-only");
                        response["model"] = p["model"].clone();
                        json!({"type":"workspaceWrite","networkAccess":false,"excludeSlashTmp":true,"excludeTmpdirEnvVar":true,"writableRoots":[cwd]})
                    } else if sandbox == "read-only" {
                        json!({"type":"readOnly"})
                    } else {
                        assert_eq!(sandbox, "workspace-write");
                        assert_eq!(
                            p["config"]["sandbox_workspace_write"]["exclude_slash_tmp"],
                            true
                        );
                        json!({"type":"workspaceWrite","excludeSlashTmp":true,"excludeTmpdirEnvVar":true,"writableRoots":[]})
                    };
                }
                reply(id, response);
            }
            Some("model/list") => reply(
                id,
                json!({"data":[{"model":"fixture-model","displayName":"Fixture Model","description":"fixture","hidden":false,"defaultReasoningEffort":"medium","supportedReasoningEfforts":[]}]}),
            ),
            Some("thread/turns/list") => {
                if thread != "thread" {
                    reply(id, json!({"data":[]}));
                    continue;
                }
                assert_eq!(p["limit"], 1);
                reply(
                    id,
                    json!({"data":[{"id":"history-turn","status":"completed","items":[
                    {"id":"early","type":"userMessage","content":[{"type":"text","text":"omitted"}]},
                    {"id":"private","type":"reasoning","summary":["PRIVATE"]},
                    {"id":"answer","type":"agentMessage","text":"final text"}
                ]}],"nextCursor":"older"}),
                );
            }
            Some("turn/start") => {
                let text = p["input"][0]["text"].as_str().unwrap();
                if matches!(text, "fixture-reject" | "fixture-uncertain") {
                    let code = if text == "fixture-reject" {
                        -32602
                    } else {
                        -32603
                    };
                    emit(json!({"id":id,"error":{"code":code,"message":"fixture error"}}));
                    continue;
                }
                reply(id, json!({"turn":turn("inProgress")}));
                if text == "fixture-parent" {
                    assert_eq!(
                        p["additionalContext"],
                        json!({
                            "e_agent_orchestration_01": {"kind":"application", "value":"é".repeat(2_000)},
                            "e_agent_orchestration_02": {"kind":"application", "value":"Second instruction"}
                        })
                    );
                    notify("turn/completed", scoped(&thread, "completed"));
                    continue;
                }
                assert!(p.get("additionalContext").is_none());
                if text == "fixture-child" {
                    assert_eq!(p["approvalPolicy"], "never");
                    assert_eq!(p["sandboxPolicy"]["networkAccess"], false);
                    match child.as_deref() {
                        Some("read-only") => assert_eq!(p["sandboxPolicy"]["type"], "readOnly"),
                        Some("workspace-write") => {
                            assert_eq!(p["sandboxPolicy"]["writableRoots"], json!([cwd]))
                        }
                        _ => panic!("child sandbox not set"),
                    }
                    notify("turn/completed", scoped(&thread, "completed"));
                    continue;
                }
                interrupt_gate = text
                    .strip_prefix("fixture-full|")
                    .map(std::path::PathBuf::from);
                assert!(interrupt_gate.is_some() || text == "fixture-smoke");
                notify(
                    "item/agentMessage/delta",
                    json!({"threadId":thread,"turnId":"turn","itemId":"assistant","delta":"Codex fixture stream"}),
                );
                if interrupt_gate.is_none() {
                    std::thread::sleep(Duration::from_secs(2));
                } else {
                    notify(
                        "item/started",
                        json!({"threadId":thread,"turnId":"turn","item":{"id":"cmd","type":"commandExecution","command":"echo fixture-only","status":"inProgress"}}),
                    );
                }
                command_review(
                    100,
                    &cwd,
                    &format!("echo {} tail-sentinel", "details ".repeat(220)),
                );
            }
            None if id == 100 => {
                assert_eq!(msg["result"]["decision"], "accept");
                mark("approved");
                if interrupt_gate.is_some() {
                    notify(
                        "item/commandExecution/outputDelta",
                        json!({"threadId":thread,"turnId":"turn","itemId":"cmd","delta":"fixture-only result"}),
                    );
                    notify(
                        "item/completed",
                        json!({"threadId":thread,"turnId":"turn","item":{"id":"cmd","type":"commandExecution","status":"completed","exitCode":0}}),
                    );
                    notify(
                        "item/started",
                        json!({"threadId":thread,"turnId":"turn","item":{"id":"patch","type":"fileChange","changes":[{"path":"fixture.txt","kind":{"type":"update"},"diff":"-old\n+new-content"}]}}),
                    );
                    emit(
                        json!({"id":101,"method":"item/fileChange/requestApproval","params":{"threadId":thread,"turnId":"turn","itemId":"patch"}}),
                    );
                }
            }
            None if id == 101 => {
                assert_eq!(msg["result"]["decision"], "decline");
                emit(
                    json!({"id":102,"method":"item/permissions/requestApproval","params":{"threadId":thread,"turnId":"turn","itemId":"grant","cwd":cwd,"permissions":{"network":{"enabled":true}}}}),
                );
            }
            None if id == 102 => {
                assert_eq!(
                    msg["result"],
                    json!({"permissions":{"network":{"enabled":true}},"scope":"turn"})
                );
                command_review(103, &cwd, "withdraw-me");
                notify(
                    "serverRequest/resolved",
                    json!({"threadId":thread,"requestId":103}),
                );
            }
            Some("turn/interrupt") => {
                assert_eq!(p, &json!({"threadId":thread,"turnId":"turn"}));
                mark("interrupted");
                reply(id, json!({}));
                if let Some(gate) = &interrupt_gate {
                    let deadline = std::time::Instant::now() + Duration::from_secs(6);
                    while !gate.exists() {
                        assert!(
                            std::time::Instant::now() < deadline,
                            "missing interrupt settlement fixture gate"
                        );
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
                notify(
                    "item/completed",
                    json!({"threadId":thread,"turnId":"turn","item":{"id":"assistant","type":"agentMessage","text":"Codex fixture stream settled"}}),
                );
                notify("turn/completed", scoped(&thread, "interrupted"));
            }
            _ => panic!("unexpected fixture message: {msg}"),
        }
    }
}
