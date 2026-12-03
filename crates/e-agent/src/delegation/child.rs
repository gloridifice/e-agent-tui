use std::{path::PathBuf, time::Duration};

use e_agent::storage::{Conversation, TaskChildState as State, TaskId, MAX_SUMMARY_BYTES};
use e_runtime::{
    agent::{InteractionEvent, TimelineEvent, TimelineFact, ToolCapability},
    delegation_guidance::format_child_task_prompt,
    AgentEvent, AgentRequest, ApprovalCeiling, BackendId, Binding, CommandEnvelope, LaunchBoundary,
    LaunchPolicy, LaunchRequest, OperationId, PromptInput, ReadableRoots, RuntimeCommand,
    RuntimeError, RuntimeErrorKind, RuntimeEventKind, RuntimeFactory, RuntimeHandle, SandboxMode,
};
use tokio::{
    sync::watch,
    time::{timeout, Instant},
};

use super::truncate;

const PROMPT: OperationId = OperationId(1);
const INTERRUPT: OperationId = OperationId(2);

struct Outcome(State, Option<String>, Option<String>);

impl Outcome {
    fn failed(reason: impl Into<String>) -> Self {
        Self(State::Failed, None, Some(reason.into()))
    }

    fn uncertain(reason: impl Into<String>) -> Self {
        Self(State::Uncertain, None, Some(reason.into()))
    }
}

pub(super) async fn run(
    lease: Conversation,
    task: TaskId,
    backend: BackendId,
    executable: PathBuf,
    cwd: PathBuf,
    brief: String,
    cancel: watch::Receiver<bool>,
) -> anyhow::Result<State> {
    let prompt = format_child_task_prompt(&cwd.to_string_lossy(), &brief);
    let boundary = LaunchBoundary {
        workspace: cwd.clone(),
        readable_roots: ReadableRoots::NativeAmbient,
        sandbox: SandboxMode::ReadOnly,
        approval_ceiling: ApprovalCeiling::Never,
    };
    let mut phase = State::Queued;
    let outcome = if *cancel.borrow() {
        Outcome(State::Cancelled, None, None)
    } else {
        let launch = LaunchRequest {
            binding: Binding {
                instance: 1,
                epoch: 1,
            }, // This worker's channels are private to the task.
            cwd,
            continuation: None,
            initial_route: None,
            policy: LaunchPolicy::ConstrainedChild {
                requested: boundary.clone(),
                parent: boundary,
            },
            host_tools: Vec::new(),
            host_mcp: None,
            system_guidance: Vec::new(),
        };
        let opened = match backend {
            BackendId::Codex => run_codex(executable, launch),
            BackendId::Pi => run_pi(executable, launch),
            _ => unreachable!("unqualified delegation target"),
        };
        match opened {
            Ok(mut child) => {
                let outcome = execute(&mut child, &lease, &task, &mut phase, prompt, cancel).await;
                let cleanup = child.shutdown().await;
                let outcome = outcome?;
                match (outcome.0, cleanup) {
                    (State::Completed | State::Cancelled, Err(_)) => {
                        Outcome::uncertain("Could not confirm child process cleanup")
                    }
                    _ => outcome,
                }
            }
            Err(error) => Outcome::failed(error.message),
        }
    };
    let Outcome(state, result, reason) = outcome;
    if phase == State::Queued && state == State::Cancelled {
        lease
            .transition_task_child(task.clone(), phase, State::Cancelling, None, None)
            .await?;
        phase = State::Cancelling;
    }
    lease
        .transition_task_child(
            task,
            phase,
            state,
            result,
            reason.map(|s| truncate(&s, 2048).into()),
        )
        .await?;
    Ok(state)
}

fn run_codex(executable: PathBuf, launch: LaunchRequest) -> Result<RuntimeHandle, RuntimeError> {
    e_codex::CodexFactory::new(executable).open(launch)
}

fn run_pi(executable: PathBuf, launch: LaunchRequest) -> Result<RuntimeHandle, RuntimeError> {
    let executable = executable.into_os_string().into_string().map_err(|_| {
        RuntimeError::new(
            RuntimeErrorKind::Rejected,
            "Pi executable path must be UTF-8",
        )
    })?;
    e_pi::session_worker::PiFactory {
        executable: Some(executable),
        compaction_path: None,
    }
    .open(launch)
}

async fn execute(
    child: &mut RuntimeHandle,
    lease: &Conversation,
    task: &TaskId,
    phase: &mut State,
    prompt: String,
    mut cancel: watch::Receiver<bool>,
) -> anyhow::Result<Outcome> {
    let startup = timeout(Duration::from_secs(30), async {
        while let Some(event) = child.recv().await {
            if event.binding != child.binding() {
                continue;
            }
            match event.kind {
                RuntimeEventKind::Ready(_) => return Ok(()),
                RuntimeEventKind::Error(error) => return Err(error.message),
                _ => {}
            }
        }
        Err("Worker closed before child readiness".into())
    });
    tokio::select! {
        biased;
        _ = cancel.wait_for(|value| *value) => return Ok(Outcome(State::Cancelled, None, None)),
        ready = startup => match ready {
            Ok(Ok(())) => {},
            Ok(Err(reason)) => return Ok(Outcome::failed(reason)),
            Err(_) => return Ok(Outcome::failed("Child startup timed out")),
        }
    }
    lease
        .transition_task_child(task.clone(), State::Queued, State::Running, None, None)
        .await?;
    *phase = State::Running;
    let send = child.command_sender();
    if send
        .try_send(CommandEnvelope {
            operation: PROMPT,
            command: RuntimeCommand::Agent(AgentRequest::Input {
                prompt: PromptInput::text(prompt),
            }),
        })
        .is_err()
    {
        return Ok(Outcome::failed("Worker closed before child submission"));
    }

    let mut deadline = Instant::now() + Duration::from_secs(15 * 60);
    let mut timed_out = false;
    let mut dispatched = false;
    let mut outcome = None;
    let mut answer = String::new();
    loop {
        tokio::select! {
            event = child.recv() => {
                let Some(event) = event else { return Ok(Outcome::uncertain("Worker closed without confirming child settlement")); };
                if event.binding != child.binding() { continue; }
                match event.kind {
                    RuntimeEventKind::Error(error) if matches!(error.kind, RuntimeErrorKind::Transport | RuntimeErrorKind::Uncertain | RuntimeErrorKind::Cancelled) => return Ok(Outcome::uncertain(error.message)),
                    RuntimeEventKind::Error(error) if event.operation == Some(PROMPT) && (error.kind == RuntimeErrorKind::Rejected || !dispatched) => return Ok(Outcome::failed(error.message)),
                    RuntimeEventKind::Agent(AgentEvent::Interaction(InteractionEvent::PromptDispatched { .. })) if event.operation == Some(PROMPT) => dispatched = true,
                    RuntimeEventKind::Agent(AgentEvent::Timeline(TimelineEvent::Append(record))) if event.operation == Some(PROMPT) => match record.fact {
                        TimelineFact::AssistantMessage { text, .. } if !text.trim().is_empty() => answer = truncate(&text, MAX_SUMMARY_BYTES).into(),
                        TimelineFact::ToolCall(tool) if matches!(&tool.capability, ToolCapability::Custom { namespace, name } if namespace == "codex" && name == "collaboration") => {
                            return Ok(Outcome::uncertain("Codex reported unexpected native collaboration; child settlement is unverified"));
                        }
                        TimelineFact::TurnEnd { reason, .. } => outcome = reason,
                        _ => {}
                    },
                    RuntimeEventKind::Agent(AgentEvent::Interaction(InteractionEvent::PromptSettlement { confirmed: true, .. })) if event.operation == Some(PROMPT) => {
                        return Ok(match outcome.as_deref() {
                            Some("completed") => Outcome(State::Completed, Some(answer), None),
                            Some("interrupted") if timed_out => Outcome::failed("Child exceeded its time limit and was interrupted"),
                            Some("interrupted") if *phase == State::Cancelling => Outcome(State::Cancelled, None, None),
                            Some(_) => Outcome::failed("Child turn did not complete successfully"),
                            None => Outcome::uncertain("Child settlement did not include a turn outcome"),
                        });
                    }
                    _ => {}
                }
                continue;
            }
            _ = cancel.wait_for(|value| *value), if *phase == State::Running => {}
            _ = tokio::time::sleep_until(deadline) => {
                if *phase == State::Cancelling { return Ok(Outcome::uncertain("Worker did not confirm child settlement after interruption")); }
                timed_out = true;
            }
        }
        lease
            .transition_task_child(task.clone(), State::Running, State::Cancelling, None, None)
            .await?;
        *phase = State::Cancelling;
        deadline = Instant::now() + Duration::from_secs(25);
        if send
            .try_send(CommandEnvelope {
                operation: INTERRUPT,
                command: RuntimeCommand::Agent(AgentRequest::Interrupt),
            })
            .is_err()
        {
            return Ok(Outcome::uncertain("Could not send the child interrupt"));
        }
    }
}
