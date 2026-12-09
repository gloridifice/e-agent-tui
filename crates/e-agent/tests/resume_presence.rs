use std::{io, time::Duration};

use e_runtime::{
    local_ipc::{Connection, Endpoint},
    shared_session::{
        AttachTarget, ClientMessage, Control, FrontendPresence, PresenceSnapshot, ServerMessage,
        Update, MAX_PRESENCE_IDS,
    },
};
use e_server::storage::{ConversationId, Store};
use tokio::time::{sleep, timeout};

const WAIT: Duration = Duration::from_secs(8);

async fn recv<T: serde::de::DeserializeOwned>(client: &mut Connection) -> Option<T> {
    timeout(WAIT, client.recv()).await.unwrap().unwrap()
}

async fn expect_presence(
    watch: &mut Connection,
    conversation: &ConversationId,
    expected: Option<FrontendPresence>,
) {
    let snapshot: PresenceSnapshot = recv(watch).await.expect("presence stream ended");
    let rows: Vec<_> = expected
        .map(|presence| (conversation.as_str().to_owned(), presence))
        .into_iter()
        .collect();
    assert_eq!(snapshot.rows, rows);
}

async fn attach(endpoint: &Endpoint, id: &ConversationId) -> (Connection, Control) {
    let mut client = endpoint.connect().await.unwrap();
    client
        .send(&ClientMessage::Attach {
            target: AttachTarget::Existing {
                conversation: id.as_str().into(),
                cursor: None,
            },
        })
        .await
        .unwrap();
    let Some(ServerMessage::Attached {
        control,
        binding: None,
        ..
    }) = recv(&mut client).await
    else {
        panic!("expected a detached attachment");
    };
    (client, control)
}

#[tokio::test]
async fn presence_tracks_roles_without_admission_or_legacy_ownership() {
    let root = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::new(root.path().join("state")).unwrap();
    let workspace = root.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let store = Store::open(Some(endpoint.state_dir().to_owned()))
        .await
        .unwrap();
    let legacy_id = ConversationId::random().unwrap();
    let legacy = store
        .create(legacy_id.clone(), workspace.clone(), "Legacy".into())
        .await
        .unwrap();
    let conversation = ConversationId::random().unwrap();
    let saved = store
        .create(conversation.clone(), workspace, "Saved".into())
        .await
        .unwrap();
    saved
        .save_draft(r#"{"agent":"codex"}"#.to_owned())
        .await
        .unwrap();
    drop(saved);
    let missing = ConversationId::random().unwrap();

    let mut server = tokio::process::Command::new(env!("CARGO_BIN_EXE_e-server"))
        .arg("--state-dir")
        .arg(endpoint.state_dir())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut watch = timeout(WAIT, async {
        loop {
            match endpoint.connect().await {
                Ok(connection) => break connection,
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::NotFound
                            | io::ErrorKind::ConnectionRefused
                            | io::ErrorKind::WouldBlock
                    ) =>
                {
                    assert!(server.try_wait().unwrap().is_none(), "e-server exited");
                    sleep(Duration::from_millis(20)).await;
                }
                Err(err) => panic!("could not connect to e-server: {err}"),
            }
        }
    })
    .await
    .unwrap();
    watch
        .send(&ClientMessage::WatchPresence {
            conversations: [&conversation, &legacy_id, &missing]
                .map(|id| id.as_str().to_owned())
                .to_vec(),
        })
        .await
        .unwrap();
    expect_presence(&mut watch, &conversation, None).await;
    // A concurrent real owner can lease the cold row while the watch lives.
    drop(store.acquire(conversation.clone()).await.unwrap());

    let (a, first) = attach(&endpoint, &conversation).await;
    assert!(first.controller);
    expect_presence(
        &mut watch,
        &conversation,
        Some(FrontendPresence::Controller),
    )
    .await;
    let (mut b, second) = attach(&endpoint, &conversation).await;
    assert!(!second.controller);
    drop(a);
    expect_presence(
        &mut watch,
        &conversation,
        Some(FrontendPresence::ObserversOnly),
    )
    .await;
    let generation = loop {
        match recv(&mut b).await.expect("observer stream ended") {
            ServerMessage::Update {
                update: Update::Control(control),
                ..
            } if control.generation > first.generation => break control.generation,
            ServerMessage::Error { message } => panic!("observer error: {message}"),
            _ => {}
        }
    };
    b.send(&ClientMessage::TakeControl { generation, id: 1 })
        .await
        .unwrap();
    expect_presence(
        &mut watch,
        &conversation,
        Some(FrontendPresence::Controller),
    )
    .await;
    drop(b);
    expect_presence(
        &mut watch,
        &conversation,
        Some(FrontendPresence::Unattached),
    )
    .await;

    watch
        .send(&ClientMessage::Attach {
            target: AttachTarget::Existing {
                conversation: conversation.as_str().into(),
                cursor: None,
            },
        })
        .await
        .unwrap();
    assert!(
        recv::<PresenceSnapshot>(&mut watch).await.is_none(),
        "watch socket accepted a mutation"
    );

    let mut oversized = endpoint.connect().await.unwrap();
    oversized
        .send(&ClientMessage::WatchPresence {
            conversations: vec![conversation.as_str().into(); MAX_PRESENCE_IDS + 1],
        })
        .await
        .unwrap();
    assert!(
        recv::<PresenceSnapshot>(&mut oversized).await.is_none(),
        "oversized presence watch was admitted"
    );
    drop(legacy);
    server.kill().await.unwrap();
}
