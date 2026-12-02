pub use e_runtime::agent::tool::*;

pub(crate) trait ToolPreviewExt {
    fn preview_reference(
        &self,
        key_prefix: &str,
        revision: crate::preview::PreviewRevision,
    ) -> Option<crate::preview::PreviewRef>;
    fn preview_content(&self) -> Option<crate::preview::PreviewContent>;
}

impl ToolPreviewExt for ToolReference {
    fn preview_reference(
        &self,
        key_prefix: &str,
        revision: crate::preview::PreviewRevision,
    ) -> Option<crate::preview::PreviewRef> {
        use crate::preview::{PreviewContent, PreviewKey, PreviewRef};
        match self {
            // File references preview the path itself (already relativized by
            // the caller against the workspace) rather than the file contents:
            // the client never reads the file for a Preview.
            Self::Path { path } => Some(PreviewRef::Inline {
                key: PreviewKey(key_prefix.into()),
                revision,
                content: PreviewContent::Path(path.clone()),
            }),
            Self::Lines { path, lines, .. } if lines.is_empty() => Some(PreviewRef::Inline {
                key: PreviewKey(key_prefix.into()),
                revision,
                content: PreviewContent::Path(path.clone()),
            }),
            _ => self.preview_content().map(|content| PreviewRef::Inline {
                key: PreviewKey(key_prefix.into()),
                revision,
                content,
            }),
        }
    }

    fn preview_content(&self) -> Option<crate::preview::PreviewContent> {
        use crate::preview::PreviewContent;
        Some(match self {
            Self::Path { path } => PreviewContent::Path(path.clone()),
            Self::Link { label, url } => PreviewContent::Link {
                label: label.clone(),
                url: url.clone(),
            },
            Self::Text { text } | Self::PlainText { text } => {
                PreviewContent::PlainText(text.clone())
            }
            Self::Diff { path, diff } => PreviewContent::Diff {
                path: path.clone(),
                source: diff.clone(),
            },
            Self::Hunks(hunks) => PreviewContent::Hunks(hunks.clone()),
            Self::Lines { path, start, lines } => PreviewContent::Lines {
                path: path.clone(),
                start: *start,
                lines: lines.clone(),
            },
            Self::SearchResult { query, matches } => PreviewContent::SearchResult {
                query: query.clone(),
                matches: matches.clone(),
            },
            Self::Command { command } => PreviewContent::Command(command.clone()),
            Self::Markdown { source } => PreviewContent::Markdown(source.clone()),
            Self::Custom { .. } => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::{PreviewContent, PreviewRef, PreviewRevision};

    #[test]
    fn file_references_preview_the_path_inline_without_deferring() {
        let revision = PreviewRevision(1);
        for reference in [
            ToolReference::Path {
                path: "src/main.rs".into(),
            },
            ToolReference::Lines {
                path: "src/main.rs".into(),
                start: 3,
                lines: Vec::new(),
            },
        ] {
            let preview = reference.preview_reference("tool:1", revision).unwrap();
            assert!(
                matches!(
                    &preview,
                    PreviewRef::Inline {
                        content: PreviewContent::Path(path),
                        ..
                    } if path == "src/main.rs"
                ),
                "file references must preview the path, never defer content: {preview:?}"
            );
        }
    }

    #[test]
    fn diff_preview_preserves_path_for_syntax_selection() {
        let content = ToolReference::Diff {
            path: Some("src/main.rs".into()),
            diff: "-old\n+new".into(),
        }
        .preview_content()
        .expect("diff preview");
        assert!(matches!(
            content,
            PreviewContent::Diff { path: Some(path), source }
                if path == "src/main.rs" && source == "-old\n+new"
        ));
    }

    #[test]
    fn relativized_rewrites_inside_paths_and_keeps_outside_absolute() {
        let workspace = Some(r"G:\workspace");
        let inside = ToolReference::Lines {
            path: r"G:\workspace\src\main.rs".into(),
            start: 1,
            lines: Vec::new(),
        };
        assert!(matches!(
            inside.relativized(workspace),
            ToolReference::Lines { path, .. } if path == "src/main.rs"
        ));
        let already_relative = ToolReference::Path {
            path: "src/main.rs".into(),
        };
        assert!(matches!(
            already_relative.relativized(workspace),
            ToolReference::Path { path } if path == "src/main.rs"
        ));
        let outside = ToolReference::Path {
            path: r"C:\other\lib.rs".into(),
        };
        assert!(matches!(
            outside.relativized(workspace),
            ToolReference::Path { path } if path == "C:/other/lib.rs"
        ));
    }
}
