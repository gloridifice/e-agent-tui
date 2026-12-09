use super::*;
use e_runtime::shared_session::Route;

pub(super) async fn controller_hold() {
    let temp = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::new(temp.path().join("state")).unwrap();
    let log = temp.path().join("fixture.log");
    let (mut server, mut a) = start_shared_server(&endpoint, &log).await;
    let (id, ca) = attach(
        &mut a,
        AttachTarget::NewCodex {
            cwd: Some(temp.path().to_owned()),
            executable: Some(std::env::current_exe().unwrap()),
            route: None,
        },
    )
    .await;
    let mut b = endpoint.connect().await.unwrap();
    let (_, cb) = attach(
        &mut b,
        AttachTarget::Existing {
            conversation: id,
            cursor: None,
        },
    )
    .await;
    assert!(ca.controller);
    assert!(!cb.controller);
    assert_eq!(ca.generation, cb.generation);

    let acquire = Action::AcquireLocalShell;
    act(&mut b, cb, 1, acquire, Some("Observer")).await;
    reply(
        &mut a,
        ClientMessage::Act {
            generation: ca.generation,
            id: 1,
            binding: Some(BINDING),
            action: Action::AcquireLocalShell,
        },
        1,
        Some("Stale native binding"),
    )
    .await;
    act(&mut a, ca, 2, Action::AcquireLocalShell, None).await;
    release(&mut b, cb.generation, 2).await;
    take(&mut b, cb, 2, Some("local shell")).await;

    release(&mut a, ca.generation, 2).await;
    act(&mut a, ca, 3, Action::AcquireLocalShell, None).await;
    release(&mut a, ca.generation, 2).await;
    release(&mut a, ca.generation + 1, 3).await;
    for (i, action) in [
        Action::SelectRoute {
            route: Route {
                backend: BackendId::Pi,
                model: None,
            },
        },
        Action::SwitchWorkspace {
            selector: "test-worktree".into(),
        },
        Action::Prompt {
            text: "must not activate".into(),
        },
    ]
    .into_iter()
    .enumerate()
    {
        act(&mut a, ca, i as u64 + 4, action, Some("local shell")).await;
    }
    take(&mut b, cb, 3, Some("local shell")).await;
    assert!(
        !log.exists(),
        "the private hold launched a native subprocess"
    );

    // Disconnect, rather than explicitly releasing the second hold. The observer
    // must see the new generation and be able to take control on its own socket.
    drop(a);
    let old = control(&mut b, cb.generation + 1).await;
    take(&mut b, old, 4, None).await;
    let next = Control {
        generation: old.generation + 1,
        controller: true,
    };
    act(
        &mut b,
        old,
        5,
        Action::AcquireLocalShell,
        Some("Stale control generation"),
    )
    .await;
    act(&mut b, next, 6, Action::AcquireLocalShell, None).await;
    release(&mut b, next.generation, 6).await;
    act(
        &mut b,
        next,
        7,
        Action::SelectRoute {
            route: Route {
                backend: BackendId::Pi,
                model: None,
            },
        },
        None,
    )
    .await;
    server.kill().await.unwrap();
    println!("Shared local shell: observer, generation, binding, release, busy and disconnect fences passed");
}

async fn attach(client: &mut Connection, target: AttachTarget) -> (String, Control) {
    client
        .send(&ClientMessage::Attach { target })
        .await
        .unwrap();
    let ServerMessage::Attached {
        conversation,
        control,
        binding: None,
        ..
    } = shared_message(client).await
    else {
        panic!("expected detached attachment");
    };
    assert!(matches!(
        shared_message(client).await,
        ServerMessage::History { .. }
    ));
    (conversation, control)
}

async fn control(client: &mut Connection, generation: u64) -> Control {
    loop {
        if let ServerMessage::Update {
            update: Update::Control(role),
            ..
        } = shared_message(client).await
        {
            if role.generation == generation {
                return role;
            }
        }
    }
}

async fn act(client: &mut Connection, role: Control, id: u64, action: Action, error: Option<&str>) {
    reply(
        client,
        ClientMessage::Act {
            generation: role.generation,
            id,
            binding: None,
            action,
        },
        id,
        error,
    )
    .await;
}

async fn take(client: &mut Connection, role: Control, id: u64, error: Option<&str>) {
    reply(
        client,
        ClientMessage::TakeControl {
            generation: role.generation,
            id,
        },
        id,
        error,
    )
    .await;
}

async fn release(client: &mut Connection, generation: u64, hold: u64) {
    client
        .send(&ClientMessage::ReleaseLocalShell { generation, hold })
        .await
        .unwrap();
}

async fn reply(client: &mut Connection, message: ClientMessage, id: u64, error: Option<&str>) {
    client.send(&message).await.unwrap();
    loop {
        match shared_frame(client).await {
            ServerMessage::Reply {
                id: received,
                error: actual,
            } => {
                assert_eq!(received, id);
                assert!(
                    match (actual.as_deref(), error) {
                        (None, None) => true,
                        (Some(actual), Some(expected)) => actual.contains(expected),
                        _ => false,
                    },
                    "request {id}: expected {error:?}, got {actual:?}"
                );
                return;
            }
            ServerMessage::Update {
                update: Update::Control(_) | Update::Route(_),
                ..
            } => {}
            _ => panic!("unexpected IPC traffic while waiting for shell-related request {id}"),
        }
    }
}
