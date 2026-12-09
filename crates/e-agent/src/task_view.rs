use e_agent::storage::{AppTask, LocalRecord, TaskDetails};

fn line(task: &AppTask) -> String {
    let mut line = format!(
        "{} {} · {} / {}{}",
        e_server::delegation::label(&task.id, &task.target_agent),
        task.id.as_str(),
        task.child_state.as_str(),
        task.delivery_state.as_str(),
        if task.dismissed_unix_ms.is_some() {
            " (dismissed)"
        } else {
            ""
        },
    );
    if let Some(workspace) = &task.workspace {
        line.push_str(&format!(" · {workspace}"));
    }
    if let Some(child) = &task.child_conversation {
        line.push_str(&format!(" · child {}", child.as_str()));
    }
    line
}

pub(crate) fn list(tasks: &[AppTask]) -> String {
    if tasks.is_empty() {
        return "No application tasks (native Pi tasks are separate).".into();
    }
    let mut lines = vec!["Application tasks (native Pi tasks are separate):".into()];
    lines.extend(tasks.iter().map(line));
    lines.push("Use /tasks show <task-id> to read the result and recent child history.".into());
    lines.join("\n")
}

pub(crate) fn show(TaskDetails { task, history }: TaskDetails) -> anyhow::Result<String> {
    let mut details = line(&task);
    if let Some(result) = task.result_summary {
        details.push_str(&format!("\nResult:\n{result}"));
    }
    if let Some(error) = task.error_reason {
        details.push_str(&format!("\nError:\n{error}"));
    }
    let Some(child) = task.child_conversation else {
        details.push_str("\nThis task has no saved child history.");
        return Ok(details);
    };
    let id = child.as_str();
    details.push_str(&format!("\n\nRecent child history (read-only): {id}\nFull history (same state root): e history read {id}"));
    let page = match history {
        Ok(Some(page)) => page,
        Ok(None) => {
            details.push_str("\nChild history is unavailable.");
            return Ok(details);
        }
        Err(error) => {
            details.push_str(&format!("\nCould not read recent child history: {error}"));
            return Ok(details);
        }
    };
    let mut lines = Vec::new();
    let mut remaining = 12 * 1024;
    for (_, entry) in page.entries.into_iter().rev() {
        let LocalRecord::Captured(record) = entry else {
            continue;
        };
        let mut line = serde_json::to_string(&record.content)?;
        if line.len() > remaining {
            line.truncate(line.floor_char_boundary(remaining));
            line.push_str(" …");
            lines.push(line);
            break;
        }
        remaining -= line.len();
        lines.push(line);
    }
    if lines.is_empty() {
        details.push_str("\nNo transcript entries have been captured yet.");
    }
    for line in lines.into_iter().rev() {
        details.push('\n');
        details.push_str(&line);
    }
    Ok(details)
}
