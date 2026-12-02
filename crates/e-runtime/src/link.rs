//! Pure discovery of link targets from Markdown.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::collections::HashSet;

pub const MAX_CANDIDATES: usize = 256;
pub const MAX_ALTERNATIVES_PER_GROUP: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathConfidence {
    High,
    Medium,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTargetKind {
    Uri,
    AbsolutePath,
    WorkspaceRelative { normalized: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCandidate {
    pub target: String,
    pub kind: LinkTargetKind,
    pub confidence: PathConfidence,
    pub retain_missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCandidateGroup {
    pub alternatives: Vec<LinkCandidate>,
    pub require_existing: bool,
}

pub fn relative_path(text: &str) -> Option<String> {
    let normalized = text.replace('\\', "/");
    let mut parts = Vec::new();
    for part in normalized.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part if part.contains(':') => return None,
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

pub fn classify(text: &str, delimited: bool) -> Option<LinkCandidate> {
    if text.is_empty()
        || text.chars().all(char::is_whitespace)
        || text.chars().all(|c| matches!(c, '/' | '\\'))
        || text.chars().any(char::is_control)
    {
        return None;
    }
    let absolute = text.starts_with('/')
        || text.starts_with("\\\\")
        || (text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && text.as_bytes().get(1) == Some(&b':')
            && matches!(text.as_bytes().get(2), Some(b'/' | b'\\')));
    let uri = text.split_once(':').is_some_and(|(scheme, rest)| {
        !rest.is_empty()
            && !rest.chars().any(char::is_whitespace)
            && !rest.starts_with(':')
            && scheme
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    if absolute {
        return Some(LinkCandidate {
            target: text.into(),
            kind: LinkTargetKind::AbsolutePath,
            confidence: PathConfidence::High,
            retain_missing: false,
        });
    }
    if uri {
        return Some(LinkCandidate {
            target: text.into(),
            kind: LinkTargetKind::Uri,
            confidence: PathConfidence::High,
            retain_missing: false,
        });
    }
    if text.contains(['=', ';', '{', '}', '"', '\'', '`', '|', '*', '<', '>']) {
        return None;
    }
    let separator = text.contains(['/', '\\']);
    let filename = text.rsplit(['/', '\\']).next().unwrap_or(text);
    let extension = filename.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty() && extension.chars().any(char::is_alphabetic)
    });
    let explicit = text.starts_with("./")
        || text.starts_with(".\\")
        || text.starts_with("../")
        || text.starts_with("..\\");
    let dotfile = text.starts_with('.') && text.len() > 1;
    let directory = text.ends_with(['/', '\\']);
    let conventional = matches!(
        text,
        "README"
            | "Makefile"
            | "Dockerfile"
            | "LICENSE"
            | "COPYING"
            | "NOTICE"
            | "Justfile"
            | "Gemfile"
            | "Procfile"
    ) || (text.len() > 1
        && text.chars().all(|c| c.is_ascii_uppercase() || c == '_'));
    if !(separator || extension || explicit || dotfile || directory || conventional || delimited) {
        return None;
    }
    Some(LinkCandidate {
        target: text.into(),
        kind: LinkTargetKind::WorkspaceRelative {
            normalized: relative_path(text)?,
        },
        confidence: if explicit || extension || dotfile || directory {
            PathConfidence::High
        } else {
            PathConfidence::Medium
        },
        retain_missing: explicit || dotfile || directory || (separator && extension),
    })
}

fn is_soft_boundary(c: char) -> bool {
    matches!(c, '（' | '【' | '〔' | '《' | '〈' | '［' | '｛')
}

fn candidate_group(text: &str, delimited: bool) -> Option<LinkCandidateGroup> {
    let complete = classify(text, delimited);
    if complete
        .as_ref()
        .is_some_and(|candidate| matches!(candidate.kind, LinkTargetKind::Uri))
    {
        return complete.map(|candidate| LinkCandidateGroup {
            alternatives: vec![candidate],
            require_existing: false,
        });
    }

    let mut alternatives = complete.into_iter().collect::<Vec<_>>();
    let mut derived = false;
    let boundaries = text
        .char_indices()
        .filter_map(|(index, c)| is_soft_boundary(c).then_some(index))
        .collect::<Vec<_>>();
    for boundary in boundaries.into_iter().rev() {
        if alternatives.len() >= MAX_ALTERNATIVES_PER_GROUP {
            break;
        }
        let prefix = trim_token(&text[..boundary]);
        let Some(candidate) = classify(prefix, delimited) else {
            continue;
        };
        if matches!(candidate.kind, LinkTargetKind::Uri)
            || alternatives
                .iter()
                .any(|existing| existing.target == candidate.target)
        {
            continue;
        }
        derived = true;
        alternatives.push(candidate);
    }
    alternatives.sort_by(|left, right| right.target.len().cmp(&left.target.len()));
    alternatives.truncate(MAX_ALTERNATIVES_PER_GROUP);
    (!alternatives.is_empty()).then_some(LinkCandidateGroup {
        alternatives,
        require_existing: derived,
    })
}

fn trim_token(mut text: &str) -> &str {
    text = text.trim_start_matches(['(', '[', '{']);
    text = text.trim_end_matches([
        '.', ',', ';', ':', '!', '?', '，', '。', '；', '：', '！', '？',
    ]);
    for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
        while text.ends_with(close) && text.matches(close).count() > text.matches(open).count() {
            text = &text[..text.len() - close.len_utf8()];
        }
    }
    text
}

fn is_hard_boundary(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | '，' | '。' | '；' | '：')
}

pub fn is_target_boundary(c: char) -> bool {
    is_hard_boundary(c)
        || is_soft_boundary(c)
        || matches!(
            c,
            '(' | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | ','
                | ';'
                | ':'
                | '！'
                | '？'
                | '）'
                | '】'
                | '〕'
                | '》'
                | '〉'
                | '］'
                | '｝'
        )
}

fn scan_text(mut text: &str, base_position: usize, add: &mut impl FnMut(&str, bool, usize)) {
    let delimiter = is_hard_boundary;
    let mut offset = 0;
    while let Some(first) = text.chars().next() {
        if matches!(first, '"' | '\'') {
            let rest = &text[first.len_utf8()..];
            if let Some(end) = rest.find(first) {
                add(
                    &rest[..end],
                    true,
                    base_position + offset + first.len_utf8(),
                );
                let consumed = first.len_utf8() + end + first.len_utf8();
                offset += consumed;
                text = &text[consumed..];
                continue;
            }
        }
        if delimiter(first) {
            offset += first.len_utf8();
            text = &text[first.len_utf8()..];
            continue;
        }
        let end = text.find(delimiter).unwrap_or(text.len());
        let raw = &text[..end];
        let token = trim_token(raw);
        let token_offset = raw.find(token).unwrap_or_default();
        let rest = text[end..].trim_start();
        let is_unquoted_command_placeholder = token.starts_with('/')
            && rest.starts_with('<')
            && rest.find('>').is_some_and(|close| {
                rest[close + 1..]
                    .chars()
                    .next()
                    .is_none_or(|next| delimiter(next))
            });
        if !is_unquoted_command_placeholder {
            add(token, false, base_position + offset + token_offset);
        }
        offset += end;
        text = &text[end..];
    }
}

pub fn discover(source: &str) -> Vec<LinkCandidateGroup> {
    let words: Vec<_> = source.split_whitespace().collect();
    let mut command_tokens: HashSet<String> = words
        .windows(2)
        .filter_map(|pair| {
            (pair[0].starts_with('/') && pair[1].starts_with('<') && pair[1].ends_with('>'))
                .then(|| trim_token(pair[0]).to_owned())
        })
        .collect();
    let quoted = source
        .match_indices('"')
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let quoted_targets = quoted
        .chunks_exact(2)
        .map(|pair| {
            (
                pair[0]..pair[1] + 1,
                source[pair[0] + 1..pair[1]].to_owned(),
            )
        })
        .collect::<Vec<_>>();
    for (_, target) in quoted_targets.iter().filter(|(_, target)| {
        target.starts_with('/') && target.contains('<') && target.contains('>')
    }) {
        command_tokens.insert(
            target
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned(),
        );
    }

    let mut seen = HashSet::new();
    let mut groups = Vec::new();
    let mut next_order = 0;
    let mut add_group = |group: LinkCandidateGroup, position: usize| {
        if group
            .alternatives
            .iter()
            .any(|candidate| command_tokens.contains(&candidate.target))
        {
            return;
        }
        let signature = (
            group
                .alternatives
                .iter()
                .map(|candidate| candidate.target.clone())
                .collect::<Vec<_>>(),
            group.require_existing,
        );
        if seen.insert(signature) {
            groups.push((position, next_order, group));
            next_order += 1;
        }
    };
    for (range, target) in &quoted_targets {
        if let Some(group) = candidate_group(target, true) {
            add_group(group, range.start + 1);
        }
    }
    let mut add = |text: &str, delimited: bool, position: usize| {
        if quoted_targets.iter().any(|(range, quoted)| {
            range.contains(&position) && quoted != text && quoted.contains(text)
        }) {
            return;
        }
        if let Some(group) = candidate_group(text, delimited) {
            add_group(group, position);
        }
    };
    let mut destinations = Vec::new();
    for (event, range) in Parser::new(source).into_offset_iter() {
        match event {
            Event::Start(Tag::Link { dest_url, .. })
            | Event::Start(Tag::Image { dest_url, .. }) => {
                let position = source[range.clone()]
                    .find(dest_url.as_ref())
                    .map(|offset| range.start + offset)
                    .unwrap_or(range.start);
                destinations.push((dest_url, position));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some((destination, position)) = destinations.pop() {
                    add(&destination, true, position);
                }
            }
            Event::Code(text) => {
                let position = source[range.clone()]
                    .find(text.as_ref())
                    .map(|offset| range.start + offset)
                    .unwrap_or(range.start);
                if candidate_group(&text, true).is_some() {
                    add(&text, true, position);
                } else {
                    scan_text(&text, position, &mut add);
                }
            }
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                scan_text(&text, range.start, &mut add);
            }
            _ => {}
        }
    }
    groups.sort_by_key(|(position, order, _)| (*position, *order));
    let groups = groups
        .into_iter()
        .map(|(_, _, group)| group)
        .collect::<Vec<_>>();
    let mut filesystem_hypotheses = 0;
    let mut bounded = Vec::new();
    for mut group in groups {
        if bounded.len() >= MAX_CANDIDATES {
            break;
        }
        let filesystem_count = group
            .alternatives
            .iter()
            .filter(|candidate| !matches!(candidate.kind, LinkTargetKind::Uri))
            .count();
        let remaining = MAX_CANDIDATES.saturating_sub(filesystem_hypotheses);
        if filesystem_count > remaining {
            group.alternatives.truncate(remaining);
        }
        if group.alternatives.is_empty() {
            continue;
        }
        filesystem_hypotheses += group
            .alternatives
            .iter()
            .filter(|candidate| !matches!(candidate.kind, LinkTargetKind::Uri))
            .count();
        bounded.push(group);
    }
    bounded
}
