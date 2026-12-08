use super::*;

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
