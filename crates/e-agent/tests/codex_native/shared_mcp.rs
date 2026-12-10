use super::*;
use e_runtime::mcp::{McpEvent, McpRequest};

pub(super) async fn run() {
    let temp = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::new(temp.path().join("state")).unwrap();
    let log = temp.path().join("fixture.log");
    let (mut server, mut client) = start_shared_server(&endpoint, &log).await;
    client
        .send(&ClientMessage::Attach {
            target: AttachTarget::NewCodex {
                cwd: Some(temp.path().to_owned()),
                executable: Some(std::env::current_exe().unwrap()),
                route: None,
            },
        })
        .await
        .unwrap();
    let ServerMessage::Attached { control, .. } = shared_message(&mut client).await else {
        panic!("expected attached frontend");
    };
    let act = |id, binding, action| ClientMessage::Act {
        generation: control.generation,
        id,
        binding,
        action,
    };
    client
        .send(&act(1, None, submit("fixture-mcp", PromptDelivery::Asap)))
        .await
        .unwrap();
    let mut binding = None;
    loop {
        match shared_message(&mut client).await {
            ServerMessage::Update {
                update: Update::Binding(attached),
                ..
            } => binding = attached,
            ServerMessage::Update {
                update: Update::Agent(AgentEvent::Session(SessionEvent::Status(AgentStatus::Idle))),
                ..
            } if binding.is_some() => break,
            _ => (),
        }
    }
    for (index, request) in [
        McpRequest::Get { id: "one".into() },
        McpRequest::Reload { id: "two".into() },
    ]
    .into_iter()
    .enumerate()
    {
        let local_id = request.id().to_owned();
        client
            .send(&act(index as u64 + 2, binding, Action::Mcp { request }))
            .await
            .unwrap();
        let mut inspected = false;
        loop {
            match shared_message(&mut client).await {
                ServerMessage::Mcp {
                    binding: owner,
                    event: McpEvent::Snapshot { id, snapshot },
                } => {
                    assert_eq!(Some(owner), binding);
                    assert_eq!(id, local_id);
                    assert_eq!(snapshot.servers.len(), 1);
                    let native = &snapshot.servers[0];
                    assert_eq!(native.name, "fixture");
                    assert_eq!(
                        native.runtime_status.as_deref(),
                        Some(if index == 0 { "unknown" } else { "connected" })
                    );
                    assert_eq!(native.auth_status.as_deref(), Some("OAuth"));
                    assert!(!native.writable);
                    assert_eq!(native.tools[0].name, "inspect");
                    assert!(!serde_json::to_string(&snapshot)
                        .unwrap()
                        .contains("private-marker"));
                    inspected = true;
                }
                ServerMessage::Mcp {
                    event: McpEvent::Finished { id, error },
                    ..
                } => {
                    assert_eq!(id, local_id);
                    assert!(error.is_none(), "MCP failed: {error:?}");
                    assert!(inspected);
                    break;
                }
                ServerMessage::Update {
                    update: Update::Agent(AgentEvent::Mcp(_)),
                    ..
                } => panic!("MCP reply entered conversation replay"),
                _ => (),
            }
        }
        loop {
            if matches!(
                shared_message(&mut client).await,
                ServerMessage::Update {
                    update: Update::Agent(AgentEvent::Session(SessionEvent::ControlPending(false))),
                    ..
                }
            ) {
                break;
            }
        }
    }
    server.kill().await.unwrap();
}
