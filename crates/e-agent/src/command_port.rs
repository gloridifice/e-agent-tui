use e_runtime::{AgentRequest, CommandEnvelope, OperationId, RuntimeCommand, RuntimeErrorKind};
use e_tui::runtime::AgentRequestPort;
use tokio::sync::mpsc;

pub(crate) struct CommandPort {
    sender: Option<mpsc::Sender<CommandEnvelope>>,
    operation: u64,
    frontend: Option<e_tui::FrontendKind>,
    native: Option<e_runtime::Capabilities>,
    rejection: Option<Rejection>,
    transcript: Option<crate::transcript::LiveTranscript>,
    pi_branch: Option<&'static str>,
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
            pi_branch: None,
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

    pub(crate) fn reviews_approvals(&self) -> bool {
        self.native
            .as_ref()
            .is_some_and(|native| matches!(native.approvals, e_runtime::Support::Available { .. }))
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

    fn pi_branch_request(&self, request: &AgentRequest) -> Option<&'static str> {
        if self.frontend != Some(e_tui::FrontendKind::Pi) {
            return None;
        }
        let AgentRequest::Command { line, .. } = request.unwrapped() else {
            return None;
        };
        match line.split_whitespace().next() {
            Some("/fork") => Some("fork"),
            Some("/clone") => Some("clone"),
            _ => None,
        }
    }

    pub(crate) fn pi_branch_pending(&self) -> bool {
        self.pi_branch.is_some()
    }

    pub(crate) fn settle_pi_branch(&mut self, id: &str) {
        if self.pi_branch == Some(id) {
            self.pi_branch = None;
        }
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
        if self.pi_branch_request(request).is_some()
            && (self.pi_branch.is_some()
                || self
                    .transcript
                    .as_ref()
                    .is_some_and(|log| !log.switch_ready() || log.has_pending_context()))
        {
            return Err("Wait for input and history delivery to settle before changing the native Pi branch");
        }
        match self.frontend {
            Some(Codex | Antigravity) if self.native.is_none() => {
                Err("Wait for native initialization")
            }
            Some(Codex | Antigravity) => match request {
                AgentRequest::ModelGet | AgentRequest::Ping => Ok(()),
                AgentRequest::Input { .. } => self
                    .transcript
                    .as_ref()
                    .ok_or("No confirmed application transcript attached")
                    .map(|_| ()),
                AgentRequest::Interrupt => Ok(()),
                AgentRequest::AnswerQuestions { .. } | AgentRequest::CancelQuestions { .. }
                    if self.frontend == Some(Codex) =>
                {
                    Ok(())
                }
                AgentRequest::DecideApproval { .. } if self.reviews_approvals() => Ok(()),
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

fn channel_rejection<T>(error: &mpsc::error::TrySendError<T>) -> &'static str {
    match error {
        mpsc::error::TrySendError::Full(_) => "Runtime request queue is full",
        mpsc::error::TrySendError::Closed(_) => "Runtime request channel is closed",
    }
}

impl CommandPort {
    pub(crate) async fn send_input(
        &mut self,
        prompt: e_runtime::PromptInput,
        artifacts: Vec<e_agent::storage::ArtifactId>,
    ) -> Result<(), String> {
        self.send(AgentRequest::Input { prompt }, artifacts).await
    }

    async fn send(
        &mut self,
        mut request: AgentRequest,
        artifacts: Vec<e_agent::storage::ArtifactId>,
    ) -> Result<(), String> {
        let original = request.clone();
        let reject = |request, message: String| Rejection {
            code: rejection_code(&request),
            message,
            draft: match request {
                AgentRequest::Input { prompt } => Some(prompt),
                _ => None,
            },
        };
        let pi_branch = self.pi_branch_request(&request);
        if let Err(reason) = self.validate(&request) {
            self.rejection = Some(reject(request, reason.into()));
            return Err(reason.into());
        }
        self.operation = self
            .operation
            .checked_add(1)
            .ok_or("Runtime operation IDs exhausted")?;
        let operation = OperationId(self.operation);
        let sender = self.sender.as_ref().expect("validated sender");
        // Preflight before writing the fence, but don't hold a permit across
        // the write: Permit::send cannot report a receiver that has gone away.
        match sender.try_reserve() {
            Ok(permit) => drop(permit),
            Err(error) => {
                let message = channel_rejection(&error);
                self.rejection = Some(reject(request, message.into()));
                return Err(message.into());
            }
        }
        let observation = if let Some(log) = &mut self.transcript {
            match log.before_send(operation, &mut request, artifacts).await {
                Ok(observation) => observation,
                Err(error) => {
                    let message = format!("Input not sent: {error}");
                    self.rejection = Some(reject(request, message.clone()));
                    return Err(message);
                }
            }
        } else {
            None
        };
        if let Some(log) = &mut self.transcript {
            if let Err(error) = log.verify_dispatch_artifacts(operation).await {
                let mut message = format!("Input not sent: {error}");
                if let Err(error) = log
                    .rejection(Some(operation), RuntimeErrorKind::Rejected)
                    .await
                {
                    message.push_str(&format!("; could not record delivery rejection: {error}"));
                }
                self.rejection = Some(reject(original, message.clone()));
                return Err(message);
            }
        }
        if let Err(error) = sender.try_send(CommandEnvelope {
            operation,
            command: RuntimeCommand::Agent(request),
        }) {
            let mut message = channel_rejection(&error).to_owned();
            if let Some(log) = &mut self.transcript {
                if let Err(error) = log
                    .rejection(Some(operation), RuntimeErrorKind::Rejected)
                    .await
                {
                    message.push_str(&format!("; could not record delivery rejection: {error}"));
                }
            }
            self.rejection = Some(reject(original, message.clone()));
            return Err(message);
        }
        if pi_branch.is_some() {
            self.pi_branch = pi_branch;
        }
        if let (Some(log), Some(text)) = (&mut self.transcript, observation) {
            log.observe_enqueued_input(text);
        }
        Ok(())
    }
}

impl AgentRequestPort for CommandPort {
    async fn send_agent_request(&mut self, request: AgentRequest) -> Result<(), String> {
        self.send(request, Vec::new()).await
    }
}
