use std::path::Path;

use e_runtime::{
    ApprovalCeiling, LaunchPolicy, LaunchRequest, ReadableRoots, RuntimeError, RuntimeErrorKind,
    SandboxMode,
};
use serde_json::{json, Value};

pub(crate) fn validate(launch: &LaunchRequest) -> Result<(), RuntimeError> {
    let LaunchPolicy::ConstrainedChild { requested, parent } = &launch.policy else {
        return Ok(());
    };
    if launch.continuation.is_some()
        || !launch.host_tools.is_empty()
        || launch.host_mcp.is_some()
        || !launch.system_guidance.is_empty()
        || requested.workspace != launch.cwd
        || requested.workspace != parent.workspace
        || requested.sandbox > parent.sandbox
        || requested.approval_ceiling > parent.approval_ceiling
    {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Rejected,
            "Codex child would exceed or change its parent boundary",
        ));
    }
    if requested.readable_roots != ReadableRoots::NativeAmbient
        || parent.readable_roots != ReadableRoots::NativeAmbient
        || requested.approval_ceiling != ApprovalCeiling::Never
    {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Unsupported,
            "Codex child launch requires native ambient reads and no approval escalation",
        ));
    }
    Ok(())
}

pub(crate) struct ChildPolicy {
    mode: SandboxMode,
    cwd: String,
}

impl ChildPolicy {
    pub(crate) fn from_launch(launch: &LaunchRequest, cwd: &str) -> Option<Self> {
        let LaunchPolicy::ConstrainedChild { requested, .. } = &launch.policy else {
            return None;
        };
        Some(Self {
            mode: requested.sandbox,
            cwd: cwd.into(),
        })
    }

    pub(crate) fn configure_thread(&self, params: &mut Value) {
        params["sandbox"] = json!(match self.mode {
            SandboxMode::ReadOnly => "read-only",
            SandboxMode::WorkspaceWrite => "workspace-write",
        });
        params["approvalPolicy"] = json!("never");
        params["approvalsReviewer"] = json!("user");
        params["ephemeral"] = json!(true);
        params["config"] = match self.mode {
            SandboxMode::ReadOnly => json!({
                "web_search": "disabled", "mcp_servers": {},
                "features.multi_agent": false, "features.apps": false, "features.plugins": false
            }),
            SandboxMode::WorkspaceWrite => json!({"sandbox_workspace_write":{
                "writable_roots":[],"network_access":false,"exclude_tmpdir_env_var":true,"exclude_slash_tmp":true
            }}),
        };
    }

    pub(crate) fn confirm_thread(&self, reply: &Value) -> Result<(), RuntimeError> {
        let sandbox = &reply["sandbox"];
        let confirmed = reply["approvalPolicy"] == "never"
            && !sandbox["networkAccess"].as_bool().unwrap_or(false)
            && sandbox.get("networkAccess").is_none_or(Value::is_boolean)
            && match self.mode {
                SandboxMode::ReadOnly => sandbox["type"] == "readOnly",
                SandboxMode::WorkspaceWrite => {
                    sandbox["type"] == "workspaceWrite"
                        && sandbox["excludeSlashTmp"] == true
                        && sandbox["excludeTmpdirEnvVar"] == true
                        && sandbox.get("writableRoots").is_none_or(|roots| {
                            roots.as_array().is_some_and(|roots| {
                                roots.iter().all(|root| {
                                    root.as_str()
                                        .is_some_and(|root| Path::new(root) == Path::new(&self.cwd))
                                })
                            })
                        })
                }
            };
        if !confirmed {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Rejected,
                "Codex did not confirm the constrained sandbox and approval policy",
            ));
        }
        Ok(())
    }

    pub(crate) fn configure_turn(&self, params: &mut Value) {
        params["cwd"] = json!(self.cwd);
        params["approvalPolicy"] = json!("never");
        params["approvalsReviewer"] = json!("user");
        params["sandboxPolicy"] = match self.mode {
            SandboxMode::ReadOnly => json!({"type":"readOnly","networkAccess":false}),
            SandboxMode::WorkspaceWrite => {
                json!({"type":"workspaceWrite","writableRoots":[self.cwd],"networkAccess":false,"excludeSlashTmp":true,"excludeTmpdirEnvVar":true})
            }
        };
    }
}
