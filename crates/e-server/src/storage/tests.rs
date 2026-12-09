use super::*;

#[tokio::test]
async fn delegated_history_survives_reopen_and_stays_out_of_resume_pages() -> Result<()> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    let root = dir.path().canonicalize()?;
    #[cfg(not(unix))]
    let root = dir.path().to_owned();
    let state = root.join("state");
    let store = Store::open(Some(state.clone())).await?;
    let id = |n: usize| ConversationId::parse(&format!("{:032x}", u128::MAX - n as u128)).unwrap();
    let parent_id = id(0);
    let parent = store
        .create(parent_id.clone(), root.clone(), "Parent".into())
        .await?;
    for n in 1..PAGE_SIZE {
        store.create(id(n), root.clone(), "Regular".into()).await?;
    }
    let binding = BindingId::random()?;
    parent
        .add_binding(Binding {
            id: binding.clone(),
            agent_instance: "pi".into(),
            compatibility: "test".into(),
            native: None,
        })
        .await?;
    parent
        .activate(None, binding.clone(), RecordId::random()?)
        .await?;
    let task = TaskId::random()?;
    let admission = || TaskAdmission {
        id: task.clone(),
        parent_binding: binding.clone(),
        parent_epoch: 1,
        parent_run: None,
        target_agent: "pi".into(),
        prompt_summary: "Brief".into(),
        workspace: root.clone(),
    };
    let child = parent.queue_task(admission()).await?;
    let child_id = child.id().clone();
    assert_ne!(child_id, parent_id);
    assert!(parent.queue_task(admission()).await.is_err());
    assert_eq!(
        parent.task(task.clone()).await?.unwrap().child_conversation,
        Some(child_id.clone())
    );
    assert_eq!(
        store
            .request(|db| Ok(db
                .sql
                .query_row("SELECT count(*) FROM conversations", [], |r| r
                    .get::<_, i64>(0))?))
            .await?,
        PAGE_SIZE as i64 + 1
    );
    parent
        .transition_task_child(
            task.clone(),
            TaskChildState::Queued,
            TaskChildState::Running,
            None,
            None,
        )
        .await?;
    for n in 0..=PAGE_SIZE {
        child
            .append(RecordContent::Assistant {
                text: n.to_string(),
            })
            .await?;
    }
    let page = parent.task_history(task.clone()).await?.unwrap();
    assert!(page.next_after.is_some());
    assert!(
        matches!(&page.entries[0].1, LocalRecord::Captured(Record { content: RecordContent::Assistant { text }, .. }) if text == "1")
    );
    let through = store.delegated_watermark(child_id.clone()).await?.unwrap();
    child
        .append(RecordContent::Assistant {
            text: "after snapshot".into(),
        })
        .await?;
    let first = store
        .delegated_records(child_id.clone(), through, Watermark::default())
        .await?;
    let rest = store
        .delegated_records(child_id.clone(), through, first.next_after.unwrap())
        .await?;
    assert_eq!(rest.records.len(), 1);
    assert!(
        matches!(&rest.records[0].1.content, RecordContent::Assistant { text } if text == &PAGE_SIZE.to_string())
    );
    let listed = store.list(None).await?;
    let recent = store.recent().await?;
    let picker = store.recent_for_picker(&root, None).await?;
    assert_eq!(
        listed.into_iter().map(|row| row.id).collect::<Vec<_>>(),
        (0..PAGE_SIZE).rev().map(id).collect::<Vec<_>>()
    );
    assert_eq!(recent.len(), PAGE_SIZE);
    assert!(recent.iter().all(|row| row.id != child_id));
    assert_eq!(picker.len(), PAGE_SIZE);
    assert!(picker.iter().all(|row| row.id != child_id));
    assert!(matches!(
        store.acquire(child_id.clone()).await,
        Err(Error::Conflict(_))
    ));
    drop(child);
    drop(parent);
    drop(store);

    // Legacy v11 had delegated history but no shared-route column.
    let sql = rusqlite::Connection::open(state.join("history.sqlite3"))?;
    sql.execute_batch(
        "ALTER TABLE conversations DROP COLUMN shared_route; PRAGMA user_version = 11;",
    )?;
    let tasks = Store::inspect_tasks(Some(state.clone()), parent_id.clone(), None).await?;
    assert_eq!(tasks[0].child_conversation.as_ref(), Some(&child_id));
    assert_eq!(
        sql.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
        11
    );
    drop(sql);
    let reopened = Store::open(Some(state)).await?;
    let parent = reopened.acquire(parent_id.clone()).await?;
    assert_eq!(parent.shared_route().await?, None);
    parent.recover_tasks().await?;
    assert_eq!(
        parent.task(task.clone()).await?.unwrap().child_state,
        TaskChildState::Uncertain
    );
    let page = parent.task_history(task).await?.unwrap();
    assert!(
        matches!(&page.entries.last().unwrap().1, LocalRecord::Captured(Record { content: RecordContent::Assistant { text }, .. }) if text == "after snapshot")
    );
    drop(parent);
    reopened.delete(parent_id).await?;
    assert_eq!(reopened.delegated_watermark(child_id).await?, None);
    Ok(())
}

#[tokio::test]
async fn shared_route_v11_survives_upgrade() -> Result<()> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    let root = dir.path().canonicalize()?;
    #[cfg(not(unix))]
    let root = dir.path().to_owned();
    let state = root.join("state");
    let store = Store::open(Some(state.clone())).await?;
    let id = ConversationId::random()?;
    let lease = store.create(id.clone(), root, "Shared".into()).await?;
    let route = r#"{"backend":"codex","model":null}"#;
    lease.save_shared_route(route.into()).await?;
    drop(lease);
    drop(store);
    let sql = rusqlite::Connection::open(state.join("history.sqlite3"))?;
    sql.execute_batch(
        "DROP INDEX delegated_conversation_by_task;
        ALTER TABLE conversations DROP COLUMN delegated_task; PRAGMA user_version = 11;",
    )?;
    assert!(Store::inspect_tasks(Some(state.clone()), id.clone(), None)
        .await?
        .is_empty());
    assert_eq!(
        sql.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
        11
    );
    let reopened = Store::open(Some(state)).await?;
    assert_eq!(
        reopened.acquire(id).await?.shared_route().await?.as_deref(),
        Some(route)
    );
    assert_eq!(
        sql.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
        12
    );
    Ok(())
}

#[tokio::test]
async fn empty_catalog_replaces_only_its_own_backend_after_reopen() -> Result<()> {
    use e_runtime::agent::{ModelDescriptor, ModelReasoning, ReasoningEffort};

    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    let root = dir.path().canonicalize()?;
    #[cfg(not(unix))]
    let root = dir.path().to_owned();
    let state = root.join("state");
    let directory = vec![ModelProvider {
        id: "provider".into(),
        name: "Provider".into(),
        models: vec![ModelDescriptor {
            id: "model".into(),
            name: "Model".into(),
            description: None,
            context_window: Some(128_000),
            reasoning: Some(ModelReasoning {
                efforts: vec![ReasoningEffort {
                    id: "low".into(),
                    name: "Low".into(),
                    description: None,
                }],
                default_effort: Some("low".into()),
            }),
        }],
    }];
    let store = Store::open(Some(state.clone())).await?;
    for backend in [BackendId::Pi, BackendId::Codex] {
        store
            .save_detached_model_catalog(backend, &directory)
            .await?;
    }
    store
        .save_detached_model_catalog(BackendId::Pi, &[])
        .await?;
    drop(store);

    let reopened = Store::open(Some(state)).await?;
    let saved: HashMap<_, _> = reopened
        .detached_model_catalogs()
        .await?
        .into_iter()
        .collect();
    assert_eq!(saved.len(), 2);
    assert!(
        saved[&BackendId::Pi].is_empty(),
        "the old Pi route was removed"
    );
    assert_eq!(saved[&BackendId::Codex], directory);
    Ok(())
}

#[tokio::test]
async fn resume_picker_scopes_workspace_before_recent_limit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    let root = dir.path().canonicalize()?;
    #[cfg(not(unix))]
    let root = dir.path().to_owned();
    let store = Store::open(Some(root.join("state"))).await?;
    let project = GitProject {
        main: dir.path().join("project"),
        common_dir: dir.path().join("project").join(".git"),
    };
    let linked = dir.path().join("linked-worktree");
    let plain = dir.path().join("plain");
    let id = |n: usize| ConversationId::parse(&format!("{n:032x}")).unwrap();

    for (n, workspace) in [(1, &project.main), (2, &linked)] {
        let checkout = GitCheckout {
            project: project.clone(),
            root: workspace.clone(),
        };
        store
            .create_in_project(id(n), workspace.clone(), "Saved".into(), Some(checkout))
            .await?;
    }
    store.create(id(3), linked.clone(), "Legacy".into()).await?;
    store.create(id(4), plain.clone(), "Plain".into()).await?;
    let foreign = GitCheckout {
        root: project.main.join("nested-repo"),
        project: GitProject {
            main: project.main.join("nested-repo"),
            common_dir: project.main.join("nested-repo").join(".git"),
        },
    };
    store
        .create_in_project(id(5), foreign.root.clone(), "Nested".into(), Some(foreign))
        .await?;
    for n in 6..6 + PAGE_SIZE {
        store
            .create(id(n), dir.path().join("plain-other"), "Unrelated".into())
            .await?;
    }

    let rows = store.recent_for_picker(&linked, Some(&project)).await?;
    let ids: Vec<_> = rows.into_iter().map(|row| row.id).collect();
    assert_eq!(ids, vec![id(3), id(2), id(1)]);
    let rows = store.recent_for_picker(&plain, None).await?;
    let ids: Vec<_> = rows.into_iter().map(|row| row.id).collect();
    assert_eq!(ids, vec![id(4)]);
    Ok(())
}
