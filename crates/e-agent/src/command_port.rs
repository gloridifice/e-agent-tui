use e_runtime::{AgentRequest, CommandEnvelope, OperationId, RuntimeCommand};
use e_tui::runtime::AgentRequestPort;
use tokio::sync::mpsc;

pub(crate) struct CommandPort {
    sender: Option<mpsc::Sender<CommandEnvelope>>,
    operation: u64,
    frontend: Option<e_tui::FrontendKind>,
    native: Option<e_runtime::Capabilities>,
    rejection: Option<Rejection>,
    transcript: Option<crate::transcript::LiveTranscript>,
}

pub(crate) struct Rejection {
    pub code: &'static str,
    pub message: String,
    pub draft: Option<e_runtime::PromptInput>,
}

impl CommandPort {
    #[cfg(test)]
    pub(crate) fn new(sender: mpsc::Sender<CommandEnvelope>) -> Self {
        let mut port = Self::detached();
        port.sender = Some(sender);
        port
    }

    pub(crate) fn detached() -> Self {
        Self {
            sender: None,
            operation: 0,
            frontend: None,
            native: None,
            rejection: None,
            transcript: None,
        }
    }

    pub(crate) fn connect(
        &mut self,
        sender: mpsc::Sender<CommandEnvelope>,
        frontend: e_tui::FrontendKind,
    ) {
        self.sender = Some(sender);
        self.frontend = Some(frontend);
    }

    pub(crate) fn set_native_ready(&mut self, capabilities: e_runtime::Capabilities) {
        self.native = Some(capabilities);
    }

    pub(crate) fn transcript(&mut self) -> &mut Option<crate::transcript::LiveTranscript> {
        &mut self.transcript
    }

    pub(crate) fn last_operation(&self) -> OperationId {
        OperationId(self.operation)
    }

    pub(crate) fn take_rejection(&mut self) -> Option<Rejection> {
        self.rejection.take()
    }

    fn validate(&self, request: &AgentRequest) -> Result<(), &'static str> {
        use e_tui::FrontendKind::{Antigravity, Codex};
        if matches!(
            request.unwrapped(),
            AgentRequest::ListSessions | AgentRequest::Attach { .. }
        ) {
            return Err("Native session selection is not available; use eagent resume <e-id>");
        }
        if self.sender.is_none() {
            return Err("Send an ordinary message before using native controls");
        }
        match self.frontend {
            Some(Codex | Antigravity) if self.native.is_none() => {
                Err("Wait for native initialization")
            }
            Some(Codex | Antigravity) => match request {
                AgentRequest::ModelGet | AgentRequest::Ping => Ok(()),
                AgentRequest::Input { .. } if self.frontend == Some(Codex) => self
                    .transcript
                    .as_ref()
                    .ok_or("No confirmed application transcript attached")
                    .map(|_| ()),
                AgentRequest::Interrupt
                | AgentRequest::AnswerQuestions { .. }
                | AgentRequest::CancelQuestions { .. }
                    if self.frontend == Some(Codex) =>
                {
                    Ok(())
                }
                AgentRequest::Input { .. } if self.frontend == Some(Antigravity) => Err(
                    "Antigravity prompt and permission handling are not qualified in this frontend",
                ),
                AgentRequest::ApprovalAnswer { .. } => {
                    Err("This frontend cannot safely review this backend's approvals")
                }
                _ => Err("This control is not available for the active backend"),
            },
            _ => Ok(()),
        }
    }
}

fn rejection_code(request: &AgentRequest) -> &'static str {
    match request.unwrapped() {
        AgentRequest::Input { .. } | AgentRequest::Steer { .. } => "input-failed",
        AgentRequest::NewInput { .. } => "new-input-failed",
        AgentRequest::Command { .. } => "command-failed",
        AgentRequest::ModelSet { .. } | AgentRequest::CapturePromptState { .. } => "model-failed",
        _ => "native-request",
    }
}

impl AgentRequestPort for CommandPort {
    async fn send_agent_request(&mut self, request: AgentRequest) -> Result<(), String> {
        let reject = |request, message: String| Rejection {
            code: rejection_code(&request),
            message,
            draft: match request {
                AgentRequest::Input { prompt } => Some(prompt),
                _ => None,
            },
        };
        if let Err(reason) = self.validate(&request) {
            self.rejection = Some(reject(request, reason.into()));
            return Err(reason.into());
        }
        self.operation = self
            .operation
            .checked_add(1)
            .ok_or("Runtime operation IDs exhausted")?;
        let operation = OperationId(self.operation);
        // Reserve local capacity first; no ledger transition on mere enqueue.
        let permit = match self
            .sender
            .as_ref()
            .expect("validated sender")
            .try_reserve()
        {
            Ok(permit) => permit,
            Err(error) => {
                let message = match error {
                    mpsc::error::TrySendError::Full(_) => "Runtime request queue is full",
                    mpsc::error::TrySendError::Closed(_) => "Runtime request channel is closed",
                };
                self.rejection = Some(reject(request, message.into()));
                return Err(message.into());
            }
        };
        if let Some(log) = &mut self.transcript {
            if let Err(error) = log.before_send(operation, &request).await {
                let message = format!("Input not sent: {error}");
                self.rejection = Some(reject(request, message.clone()));
                return Err(message);
            }
        }
        permit.send(CommandEnvelope {
            operation,
            command: RuntimeCommand::Agent(request),
        });
        Ok(())
    }
}
