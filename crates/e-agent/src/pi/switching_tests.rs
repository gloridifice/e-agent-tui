use super::*;
use e_agent::storage::{
    RecordContent, Store, TaskAdmission, TaskChildState, TaskDeliveryState, TaskId,
};
use e_runtime::{
    agent::{AgentStatus, SessionEvent},
    RuntimeEvent, RuntimeEventKind,
};
use e_tui::runtime::state::AppTaskAction;

async fn candidate(slot: &mut Conversation, backend: BackendId) -> anyhow::Result<Candidate> {
    let source_epoch = slot.projection_epoch;
    let binding = Binding {
        instance: slot.id.0,
        epoch: slot.allocate_epoch()?,
    };
    let watermark = slot.local().lease().watermark().await?;
    let worker = Worker::Native(e_runtime::spawn_runtime(
        binding,
        |mut endpoint| async move {
            let _ = endpoint.shutdown.wait_for(|stop| *stop).await;
            Ok(())
        },
    ));
    Ok(Candidate {
        source_epoch,
        plan: LaunchPlan {
            binding,
            backend,
            route: None,
            compatibility: backend.name().into(),
            watermark,
            reuse: None,
            pi_dir: None,
        },
        worker,
        bridge: Some(delegation::Bridge::start().await?),
        aliases: None,
        history: Arc::new(std::sync::Mutex::new(HistoryRecorder::Unavailable)),
        events: vec![AgentEvent::Session(SessionEvent::Attached(
            AttachedSession {
                protocol_version: None,
                max_frame_bytes: None,
                id: backend.name().into(),
                status: AgentStatus::Idle,
                provider: None,
                model: None,
                mode: None,
                title: None,
                workspace: Some(slot.local().cwd.to_string_lossy().into()),
            },
        ))],
        continuation: None,
        availability: None,
        capabilities: None,
        deadline: Instant::now(),
    })
}

#[tokio::test]
async fn switch_with_application_tasks_keeps_old_results_out_of_replacement() -> anyhow::Result<()>
{
    let root = tempfile::tempdir()?;
    let store = Store::open(Some(root.path().join("state"))).await?;
    let local =
        LocalConversation::open(&store, None, root.path().into(), BackendId::Antigravity).await?;
    let mut slot = Conversation::open(SessionId(1), local, &Config::default(), true)?;
    slot.local_mut().materialize().await?;
    let mut scheduler = FrameScheduler::new(Instant::now());
    let source = candidate(&mut slot, BackendId::Antigravity).await?;
    slot.install(source);
    slot.finish_startup(&mut scheduler)
        .await
        .map_err(anyhow::Error::msg)?;
    let lease = slot.local().lease().clone();
    let (binding, run) = slot
        .command_port
        .transcript()
        .as_ref()
        .unwrap()
        .task_parent();
    let old = crate::delegation::Parent {
        binding,
        run,
        epoch: slot.projection_epoch,
    };
    let first = TaskId::random()?;
    let second = TaskId::random()?;
    let active = TaskId::random()?;
    let mut first_child = None;
    for id in [&first, &second, &active] {
        let child = lease
            .queue_task(TaskAdmission {
                id: id.clone(),
                parent_binding: old.binding.clone(),
                parent_epoch: old.epoch as i64,
                parent_run: None,
                target_agent: "pi".into(),
                prompt_summary: "fixture inspection".into(),
                workspace: slot.local().cwd.clone(),
            })
            .await?;
        if id == &first {
            child
                .append(RecordContent::Assistant {
                    text: "old child transcript".into(),
                })
                .await?;
            first_child = Some(child.id().clone());
        }
        lease
            .transition_task_child(
                id.clone(),
                TaskChildState::Queued,
                TaskChildState::Running,
                None,
                None,
            )
            .await?;
    }
    for id in [&first, &second] {
        lease
            .transition_task_child(
                id.clone(),
                TaskChildState::Running,
                TaskChildState::Failed,
                Some("old result".into()),
                Some("old error".into()),
            )
            .await?;
    }
    lease
        .transition_task_delivery(
            first.clone(),
            TaskDeliveryState::Pending,
            TaskDeliveryState::Delivered,
        )
        .await?;
    assert_eq!(
        lease
            .pending_task_result(old.binding.clone(), old.epoch as i64)
            .await?
            .unwrap()
            .id,
        second
    );
    let next = candidate(&mut slot, BackendId::Codex).await?;
    let binding = next.plan.binding;
    slot.candidate = Some(next);
    let mut cleanup = tokio::task::JoinSet::new();
    slot.candidate_event(
        binding.epoch,
        Some(Inbound::Native(Some(RuntimeEvent {
            binding,
            operation: None,
            kind: RuntimeEventKind::Ready(Default::default()),
        }))),
        false,
        &mut scheduler,
        &mut cleanup,
    )
    .await
    .map_err(anyhow::Error::msg)?;

    assert_eq!(
        slot.frontend,
        e_tui::FrontendKind::Codex,
        "application tasks must not block commit"
    );
    assert_eq!(slot.local().id(), &lease.info().await?.id);
    let (binding, run) = slot
        .command_port
        .transcript()
        .as_ref()
        .unwrap()
        .task_parent();
    let replacement = crate::delegation::Parent {
        binding,
        run,
        epoch: slot.projection_epoch,
    };
    assert!(!replacement.owns(&lease.task(first.clone()).await?.unwrap()));
    assert!(lease
        .pending_task_result(replacement.binding, replacement.epoch as i64)
        .await?
        .is_none());
    let first_child = first_child.unwrap();
    let list = slot.local().task_command(AppTaskAction::List).await?;
    assert!(list.contains(first_child.as_str()));
    for id in [first.clone(), second] {
        let details = slot
            .local()
            .task_command(AppTaskAction::Show(id.as_str().into()))
            .await?;
        assert!(
            details.contains("Failed / Unreconciled")
                && details.contains("old result")
                && details.contains("old error")
        );
        if id == first {
            assert!(details.contains("old child transcript"));
            assert!(details.contains(&format!("e history read {}", first_child.as_str())));
        }
        assert!(lease
            .transition_task_delivery(
                id,
                TaskDeliveryState::Delivered,
                TaskDeliveryState::Consumed
            )
            .await
            .is_err());
    }
    assert_eq!(
        lease.task(active).await?.unwrap().child_state,
        TaskChildState::Running
    );
    slot.shutdown().await?;
    cleanup.join_all().await;
    Ok(())
}
