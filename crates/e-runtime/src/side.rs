#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionId(pub u64);

#[derive(Debug)]
pub struct SessionEnvelope<T> {
    pub session: SessionId,
    pub payload: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideSessionKind {
    Clone,
    New,
    Fork,
    ForkLatest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideSessionSeed {
    /// Opaque backend attachment identity; absent for a not-yet-persisted branch.
    pub session_id: Option<String>,
    pub workspace: String,
    pub model: Option<crate::agent::ModelSelection>,
    pub editor_text: String,
    pub parent_session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidePreparationResult {
    Ready(SideSessionSeed),
    Unavailable,
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideCreation {
    pub session: SessionId,
    pub source: SessionId,
    pub kind: SideSessionKind,
}

impl SideCreation {
    pub fn session(self) -> SessionId {
        self.session
    }

    pub fn source(self) -> SessionId {
        self.source
    }

    pub fn kind(self) -> SideSessionKind {
        self.kind
    }
}
