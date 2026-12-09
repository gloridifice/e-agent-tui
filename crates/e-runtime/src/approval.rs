use crate::Binding;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ApprovalKey {
    pub binding: Binding,
    pub request_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ApprovalDecision {
    Approve,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ApprovalAction {
    Command,
    FileChange,
    Permission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ApprovalScope {
    Once,
    Turn,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ApprovalField {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ApprovalReview {
    pub key: ApprovalKey,
    pub action: ApprovalAction,
    pub scope: ApprovalScope,
    pub fields: Vec<ApprovalField>,
    pub reason: Option<String>,
    pub child_task: Option<String>,
}

impl ApprovalReview {
    /// Refuse unreviewable requests rather than silently shortening them.
    pub fn is_reviewable(&self, label: &str) -> bool {
        let fields = self.fields.iter().flat_map(|f| [&*f.label, &*f.value]);
        let text = std::iter::once(label)
            .chain(fields)
            .chain(self.reason.as_deref())
            .chain(self.child_task.as_deref());
        let mut bytes = 0;
        !label.trim().is_empty()
            && !label.contains('\n')
            && !self.fields.is_empty()
            && self.fields.iter().all(|f| !f.label.trim().is_empty() && !f.label.contains('\n'))
            && text.into_iter().all(|text| {
            bytes += text.len();
            bytes <= 64 * 1024 && !text.chars().any(|ch| {
                (ch.is_control() && ch != '\n')
                    || matches!(ch, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
        })
    }
}
