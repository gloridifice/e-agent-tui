use super::*;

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
