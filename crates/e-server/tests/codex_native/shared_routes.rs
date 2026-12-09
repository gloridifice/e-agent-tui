use super::*;
use e_runtime::shared_session::Route;

pub(super) async fn detached_selection() {
    let temp = tempfile::tempdir().unwrap();
    let endpoint = Endpoint::new(temp.path().join("state")).unwrap();
    let log = temp.path().join("fixture.log");
    let store = Store::open(Some(endpoint.state_dir().to_owned()))
        .await
        .unwrap();
    let conversation = ConversationId::random().unwrap();
    let lease = store
        .create(
            conversation.clone(),
            temp.path().to_owned(),
            "Legacy fixture".into(),
        )
        .await
        .unwrap();
    let draft = json!({"agent":"pi", "composer":{"text":"private legacy draft"}}).to_string();
    lease.save_draft(draft.clone()).await.unwrap();
    drop(lease);

    let open = || ClientMessage::Attach {
        target: AttachTarget::Existing {
            conversation: conversation.as_str().to_owned(),
            cursor: None,
        },
    };
    let selection = ModelSelection {
        provider: "test".into(),
        model: "fixture-model".into(),
        reasoning_effort: None,
    };
    let select = |generation, id| ClientMessage::Act {
        generation,
        id,
        binding: None,
        action: Action::SelectRoute {
            route: Route {
                backend: BackendId::Codex,
                model: Some(selection.clone()),
            },
        },
    };
    let (mut server, mut controller) = start_shared_server(&endpoint, &log).await;
    controller.send(&open()).await.unwrap();
    let ServerMessage::Attached {
        control,
        backend: BackendId::Pi,
        binding: None,
        ..
    } = shared_message(&mut controller).await
    else {
        panic!("expected the saved, detached Pi conversation")
    };
    assert!(control.controller);
    assert!(matches!(
        shared_message(&mut controller).await,
        ServerMessage::History { .. }
    ));
    assert!(matches!(
        shared_message(&mut controller).await,
        ServerMessage::Update {
            update: Update::Control(_),
            ..
        }
    ));

    let mut observer = endpoint.connect().await.unwrap();
    observer.send(&open()).await.unwrap();
    assert!(
        matches!(shared_message(&mut observer).await, ServerMessage::Attached { control: role, .. } if !role.controller && role.generation == control.generation)
    );
    assert!(matches!(
        shared_message(&mut observer).await,
        ServerMessage::History { .. }
    ));
    assert!(matches!(
        shared_message(&mut observer).await,
        ServerMessage::Update {
            update: Update::Control(_),
            ..
        }
    ));
    observer.send(&select(control.generation, 1)).await.unwrap();
    assert!(
        matches!(shared_frame(&mut observer).await, ServerMessage::Reply { id: 1, error: Some(error) } if error.contains("Observer"))
    );
    controller
        .send(&select(control.generation, 1))
        .await
        .unwrap();
    for peer in [&mut controller, &mut observer] {
        assert!(
            matches!(shared_message(peer).await, ServerMessage::Update { update: Update::Route(Route { backend: BackendId::Codex, model: Some(actual) }), .. } if actual == selection)
        );
    }
    assert!(matches!(
        shared_message(&mut controller).await,
        ServerMessage::Reply { id: 1, error: None }
    ));
    assert!(!log.exists(), "route selection launched the native fixture");
    server.kill().await.unwrap();

    let (mut server, mut reopened) = start_shared_server(&endpoint, &log).await;
    reopened.send(&open()).await.unwrap();
    let ServerMessage::Attached {
        conversation: id,
        control,
        backend: BackendId::Codex,
        route: Some(actual),
        binding: None,
        seed_draft,
        ..
    } = shared_message(&mut reopened).await
    else {
        panic!("durable route did not survive server restart")
    };
    assert_eq!(id, conversation.as_str());
    assert_eq!(actual, selection);
    assert_eq!(seed_draft.as_deref(), Some(draft.as_str()));
    assert!(!log.exists(), "reopening launched the native fixture");
    reopened
        .send(&ClientMessage::Act {
            generation: control.generation,
            id: 1,
            binding: None,
            action: Action::Prompt {
                text: "fixture route activation".into(),
            },
        })
        .await
        .unwrap();
    loop {
        if matches!(
            shared_message(&mut reopened).await,
            ServerMessage::Reply { id: 1, error: None }
        ) {
            break;
        }
    }
    assert!(log.exists(), "send never launched the native fixture");
    server.kill().await.unwrap();
}

pub(super) async fn attached_selection() {
    use e_server::storage::{LocalRecord, Record, TaskChildState, TaskDeliveryState};
    use shared_children::request;

    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path().join("workspace");
    fs::create_dir(&cwd).unwrap();
    fs::write(cwd.join("route-fixture"), "").unwrap();
    let log = temp.path().join("fixture.log");
    let endpoint = Endpoint::new(temp.path().join("state")).unwrap();
    let (mut server, mut controller) = start_shared_server(&endpoint, &log).await;
    controller
        .send(&ClientMessage::Attach {
            target: AttachTarget::NewCodex {
                cwd: Some(cwd.canonicalize().unwrap()),
                executable: Some(std::env::current_exe().unwrap()),
                route: None,
            },
        })
        .await
        .unwrap();
    let ServerMessage::Attached {
        conversation,
        control,
        ..
    } = shared_message(&mut controller).await
    else {
        panic!("expected new actor")
    };
    let conversation = ConversationId::parse(&conversation).unwrap();
    let mut observer = endpoint.connect().await.unwrap();
    observer
        .send(&ClientMessage::Attach {
            target: AttachTarget::Existing {
                conversation: conversation.as_str().into(),
                cursor: None,
            },
        })
        .await
        .unwrap();
    let ServerMessage::Attached {
        control: observer_role,
        ..
    } = shared_message(&mut observer).await
    else {
        panic!("expected observer")
    };
    assert!(!observer_role.controller);
    request(
        &mut controller,
        control,
        None,
        1,
        Action::Prompt {
            text: "fixture-scoped-parent".into(),
        },
        None,
    )
    .await;
    let key = loop {
        if let ServerMessage::Update {
            update:
                Update::Agent(AgentEvent::Interaction(InteractionEvent::Approval {
                    review: Some(review),
                    ..
                })),
            ..
        } = shared_message(&mut controller).await
        {
            break review.key;
        }
    };
    let source = Some(key.binding);
    let selection = || Action::SelectRoute {
        route: Route {
            backend: BackendId::Codex,
            model: Some(ModelSelection {
                provider: "test".into(),
                model: "fixture-switch".into(),
                reasoning_effort: None,
            }),
        },
    };
    request(
        &mut observer,
        observer_role,
        source,
        1,
        selection(),
        Some("Observer"),
    )
    .await;
    request(
        &mut controller,
        control,
        source,
        2,
        selection(),
        Some("decisions"),
    )
    .await;
    request(
        &mut controller,
        control,
        source,
        3,
        Action::QueueAfterTurn {
            text: "never send this queue entry".into(),
        },
        None,
    )
    .await;
    request(
        &mut controller,
        control,
        source,
        4,
        selection(),
        Some("queued work"),
    )
    .await;
    request(
        &mut controller,
        control,
        source,
        5,
        Action::CancelQueuedPrompt,
        None,
    )
    .await;
    let approval = || Action::DecideApproval {
        key: key.clone(),
        decision: ApprovalDecision::Approve,
    };
    request(&mut controller, control, source, 6, approval(), None).await;
    fs::write(cwd.join("finish-parent"), "").unwrap();
    loop {
        if matches!(
            shared_message(&mut controller).await,
            ServerMessage::Update {
                update: Update::Agent(AgentEvent::Session(SessionEvent::Status(AgentStatus::Idle))),
                ..
            }
        ) {
            break;
        }
    }
    for (id, child) in [(7, "running"), (8, "pending")] {
        request(
            &mut controller,
            control,
            source,
            id,
            Action::DelegateCodex {
                brief: format!("fixture-route-child-{child}"),
            },
            None,
        )
        .await;
    }
    let state = endpoint.state_dir().to_owned();
    let current_tasks = || Store::inspect_tasks(Some(state.clone()), conversation.clone(), None);
    let wait_log = |text: &'static str| {
        let log = log.clone();
        async move {
            tokio::time::timeout(Duration::from_secs(8), async {
                while !fs::read_to_string(&log).unwrap_or_default().contains(text) {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                }
            })
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "fixture did not reach {text}: {:?}",
                    fs::read_to_string(&log)
                )
            });
        }
    };
    wait_log("child-running:running").await;
    wait_log("child-running:pending").await;
    controller
        .send(&ClientMessage::Act {
            generation: control.generation,
            id: 9,
            binding: source,
            action: selection(),
        })
        .await
        .unwrap();
    tokio::select! {
        _ = wait_log("candidate-started") => {},
        ServerMessage::Reply { error, .. } = shared_frame(&mut controller) => panic!("candidate did not start: {error:?}"),
    }
    let cancel = || ClientMessage::CancelRouteSelection {
        generation: control.generation,
        binding: source.unwrap(),
        selection: 9,
    };
    controller.send(&cancel()).await.unwrap();
    loop {
        match shared_frame(&mut controller).await {
            ServerMessage::Reply { id: 9, error } => {
                assert!(error.is_some_and(|error| error.contains("Switch cancelled")));
                break;
            }
            ServerMessage::Update {
                update: Update::Binding(binding),
                ..
            } => assert_eq!(binding, source, "cancelled candidate replaced the source"),
            ServerMessage::Update { .. } => {}
            _ => panic!("unexpected frame before route cancellation reply"),
        }
    }
    controller
        .send(&ClientMessage::Act {
            generation: control.generation,
            id: 10,
            binding: source,
            action: selection(),
        })
        .await
        .unwrap();
    controller.send(&cancel()).await.unwrap();
    observer
        .send(&ClientMessage::CancelRouteSelection {
            generation: control.generation,
            binding: source.unwrap(),
            selection: 10,
        })
        .await
        .unwrap();
    fs::write(cwd.join("finish-pending"), "").unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let tasks = current_tasks().await.unwrap();
            if tasks
                .iter()
                .any(|task| task.child_state == TaskChildState::Completed)
            {
                assert_eq!(tasks.len(), 2);
                assert!(tasks
                    .iter()
                    .all(|task| task.delivery_state == TaskDeliveryState::Pending));
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("result did not settle while candidate was preparing");
    fs::write(cwd.join("release-candidate"), "").unwrap();
    let mut replacement = None;
    loop {
        match shared_message(&mut controller).await {
            ServerMessage::Update {
                update: Update::Binding(Some(binding)),
                ..
            } => replacement = Some(binding),
            ServerMessage::Reply {
                id: 10,
                error: None,
            } => break,
            ServerMessage::Reply { id: 10, error } => panic!("retry selection rejected: {error:?}"),
            _ => {}
        }
    }
    assert!(replacement.is_some() && replacement != source);
    loop {
        if let ServerMessage::Update {
            update: Update::Binding(Some(binding)),
            ..
        } = shared_message(&mut observer).await
        {
            if Some(binding) != source {
                assert_eq!(Some(binding), replacement);
                break;
            }
        }
    }
    let tasks = current_tasks().await.unwrap();
    assert!(tasks
        .iter()
        .any(|task| task.child_state == TaskChildState::Running));
    assert!(tasks
        .iter()
        .any(|task| task.child_state == TaskChildState::Completed
            && task.delivery_state == TaskDeliveryState::Unreconciled));
    let duplicate_store = Store::open(Some(state.clone())).await.unwrap();
    assert!(
        duplicate_store.acquire(conversation.clone()).await.is_err(),
        "actor dropped its conversation lease"
    );
    request(
        &mut controller,
        control,
        source,
        11,
        approval(),
        Some("Stale native binding"),
    )
    .await;
    request(
        &mut controller,
        control,
        replacement,
        12,
        approval(),
        Some("no longer pending"),
    )
    .await;
    let old = tasks
        .iter()
        .find(|task| task.child_state == TaskChildState::Running)
        .unwrap();
    request(
        &mut controller,
        control,
        replacement,
        13,
        Action::CancelChild {
            task: old.id.as_str().into(),
        },
        Some("different parent binding"),
    )
    .await;
    fs::write(cwd.join("finish-running"), "").unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        while !current_tasks()
            .await
            .unwrap()
            .iter()
            .all(|task| task.delivery_state == TaskDeliveryState::Unreconciled)
        {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("retired running child never completed");
    for task in current_tasks().await.unwrap() {
        assert_eq!(task.parent_binding, old.parent_binding);
        assert_eq!(task.child_state, TaskChildState::Completed);
        let details = Store::read_task_details(state.clone(), conversation.clone(), task.id)
            .await
            .unwrap()
            .unwrap();
        let history = details.history.unwrap().unwrap();
        assert!(history.entries.iter().any(|(_, record)| matches!(
            record,
            LocalRecord::Captured(Record { content: RecordContent::Assistant { text }, .. })
                if text.starts_with("child answer ")
        )));
    }
    let decisions = request(
        &mut controller,
        control,
        replacement,
        14,
        Action::Prompt {
            text: "fixture-route-probe".into(),
        },
        None,
    )
    .await;
    assert!(
        decisions.is_empty(),
        "retired child approval escaped its binding"
    );
    wait_log("replacement-prompt").await;
    loop {
        match shared_message(&mut observer).await {
            ServerMessage::Update {
                update: Update::ChildDecisions(decisions),
                ..
            } => {
                assert!(
                    decisions.is_empty(),
                    "observer saw a retired child approval"
                );
            }
            ServerMessage::Update {
                update: Update::Agent(AgentEvent::Session(SessionEvent::Status(AgentStatus::Idle))),
                ..
            } => break,
            _ => {}
        }
    }
    loop {
        if matches!(
            shared_message(&mut controller).await,
            ServerMessage::Update {
                update: Update::Agent(AgentEvent::Session(SessionEvent::Status(AgentStatus::Idle))),
                ..
            }
        ) {
            break;
        }
    }
    request(
        &mut controller,
        control,
        replacement,
        15,
        Action::SelectRoute {
            route: Route {
                backend: BackendId::Codex,
                model: None,
            },
        },
        Some("native collaboration"),
    )
    .await;
    request(
        &mut controller,
        control,
        replacement,
        16,
        Action::DismissTask {
            task: old.id.as_str().into(),
        },
        None,
    )
    .await;
    let dismissed = Store::read_task_details(state, conversation, old.id.clone())
        .await
        .unwrap()
        .unwrap()
        .task;
    assert!(dismissed.dismissed_unix_ms.is_some());
    assert_eq!(dismissed.delivery_state, TaskDeliveryState::Unreconciled);
    server.kill().await.unwrap();
}
