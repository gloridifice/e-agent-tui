//! Persisted letter associations use exact provider/model identities.

pub use e_runtime::model_preferences::{ModelMark, ModelMarks};

/// Return the mark and the byte offset of the prompt body.
pub fn prefix(text: &str) -> Option<(char, usize)> {
    let rest = text.strip_prefix("//")?;
    let letter = rest.chars().next()?;
    if !letter.is_ascii_lowercase() {
        return None;
    }
    let tail = &rest[1..];
    if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
        return None;
    }
    Some((letter, text.len() - tail.trim_start().len()))
}

#[cfg(test)]
mod tests {
    use crate::Config;

    #[test]
    fn model_marks_toggle_reassign_and_round_trip() {
        let mut config = Config::from_user_toml("theme = 'ferra'").unwrap();
        assert_eq!(config.model_marks.get('a'), None);
        config.model_marks.toggle('a', "p", "m");
        config.model_marks.toggle('b', "p", "other");
        config.model_marks.toggle('b', "p", "m");
        assert_eq!(config.model_marks.get('a'), None);
        assert_eq!(config.model_marks.letter("p", "other"), None);
        assert_eq!(config.model_marks.letter("p", "m"), Some('b'));
        config.model_marks.toggle('a', "other-provider", "m");
        let serialized = toml::to_string(&config).unwrap();
        let mut restored = Config::from_user_toml(&serialized).unwrap();
        assert_eq!(restored.model_marks, config.model_marks);
        restored.model_marks.toggle('b', "p", "m");
        assert_eq!(restored.model_marks.get('b'), None);
        assert_eq!(
            restored.model_marks.letter("other-provider", "m"),
            Some('a')
        );
    }

    #[test]
    fn model_marks_reject_invalid_persisted_associations() {
        for source in [
            "model_marks = [{ letter = 'A', provider = 'p', model = 'm' }]",
            "model_marks = [{ letter = '1', provider = 'p', model = 'm' }]",
            "model_marks = [{ letter = 'a', provider = 'p', model = 'm', unknown = true }]",
            "model_marks = [{ letter = 'a', provider = 'p', model = 'm' }, { letter = 'a', provider = 'q', model = 'm' }]",
            "model_marks = [{ letter = 'a', provider = 'p', model = 'm' }, { letter = 'b', provider = 'p', model = 'm' }]",
        ] {
            assert!(Config::from_user_toml(source).is_err(), "{source}");
        }
    }
}
