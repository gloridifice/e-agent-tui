use std::path::Path;

pub(super) struct Assets(tempfile::TempDir);

impl Assets {
    pub(super) fn materialize() -> anyhow::Result<Self> {
        let directory = tempfile::tempdir()?;
        for (name, source) in [
            ("pie-companion.mjs", include_str!("companion.mjs")),
            ("pie-mcp-companion.mjs", include_str!("mcp_companion.mjs")),
            ("pie-subagents.mjs", include_str!("subagents.mjs")),
            ("pie-btw-companion.mjs", include_str!("btw_companion.mjs")),
            ("pie-side-companion.mjs", include_str!("side_companion.mjs")),
            ("pie-side-helper.mjs", include_str!("side_helper.mjs")),
        ] {
            let path = directory.path().join(name);
            std::fs::write(&path, source)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            }
        }
        Ok(Self(directory))
    }

    pub(super) fn directory(&self) -> &Path {
        self.0.path()
    }
}
