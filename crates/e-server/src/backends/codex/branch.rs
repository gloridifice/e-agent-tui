use std::path::{Path, PathBuf};

use anyhow::{ensure, Context};
use e_runtime::RuntimeErrorKind;
use serde_json::{json, Value};

use super::{process, protocol::valid_id, wire::Wire};

pub(crate) async fn prepare(
    cwd: &Path,
    executable: Option<PathBuf>,
    source: &str,
    before_turn: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let executable = executable
        .or_else(|| std::env::var_os("EAGENT_CODEX_EXECUTABLE").map(PathBuf::from))
        .or_else(process::discover)
        .context("Native Codex CLI was not located")?;
    ensure!(valid_id(source), "Invalid source Codex thread");
    let mut wire = Wire::spawn(&executable, cwd)?;
    let result = async {
        wire.initialize(true).await?;
        let result = match wire
            .exchange(
                "thread/read",
                json!({"threadId": source, "includeTurns": true}),
            )
            .await
        {
            Ok(result) => result,
            Err(error) if error.kind == RuntimeErrorKind::Rejected => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let thread = &result["thread"];
        verify_thread(thread, cwd, source)?;
        let turns = turn_ids(thread)?;
        let cut = match before_turn {
            Some(anchor) => match turns.iter().position(|turn| *turn == anchor) {
                Some(index) if index > 0 => index,
                _ => return Ok(None),
            },
            None => turns.len(),
        };
        let mut params = json!({"threadId": source, "cwd": cwd, "excludeTurns": false});
        if before_turn.is_some() {
            params["lastTurnId"] = json!(turns[cut - 1]);
        }
        let response = match wire.exchange("thread/fork", params).await {
            Ok(response) => response,
            Err(error) if error.kind == RuntimeErrorKind::Unsupported => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let target = &response["thread"];
        let id = target["id"]
            .as_str()
            .filter(|id| valid_id(id) && *id != source)
            .context("Codex fork did not report an independent thread")?;
        verify_thread(target, cwd, id)?;
        ensure!(
            target["forkedFromId"].as_str() == Some(source) && turn_ids(target)? == turns[..cut],
            "Codex fork did not confirm the requested history boundary"
        );
        Ok(Some(id.to_owned()))
    }
    .await;
    let cleanup = wire.shutdown().await;
    result.and_then(|result| cleanup.map(|()| result).map_err(Into::into))
}

fn verify_thread(thread: &Value, cwd: &Path, expected: &str) -> anyhow::Result<()> {
    ensure!(
        thread["id"].as_str() == Some(expected)
            && thread["cwd"]
                .as_str()
                .is_some_and(|path| crate::worktrees::same_path(Path::new(path), cwd)),
        "Codex branch thread did not confirm its identity and workspace"
    );
    Ok(())
}

fn turn_ids(thread: &Value) -> anyhow::Result<Vec<&str>> {
    let turns = thread["turns"]
        .as_array()
        .context("Codex branch did not return its turns")?;
    turns
        .iter()
        .map(|turn| {
            turn["id"]
                .as_str()
                .filter(|id| valid_id(id))
                .context("Codex branch returned a turn without identity")
        })
        .collect()
}
