//! Saved effort preferences keyed by exact provider/model identities.

pub use e_runtime::model_preferences::{ModelDefaultEffort, ModelDefaultEfforts};

#[cfg(test)]
mod tests {
    use crate::Config;

    #[test]
    fn model_defaults_round_trip_update_and_keep_providers_separate() {
        let mut config = Config::from_user_toml("theme = 'ferra'").unwrap();
        assert_eq!(config.model_default_efforts.get("p", "m"), None);
        config.model_default_efforts.set("p", "m", "low");
        config.model_default_efforts.set("q", "m", "medium");
        config.model_default_efforts.set("p", "m", "high");
        let text = toml::to_string_pretty(&config).unwrap();
        let restored = Config::from_user_toml(&text).unwrap();
        assert_eq!(restored.model_default_efforts, config.model_default_efforts);
        assert_eq!(restored.model_default_efforts.get("p", "m"), Some("high"));
        assert_eq!(restored.model_default_efforts.get("q", "m"), Some("medium"));
        assert_eq!(restored.model_default_efforts.get("P", "m"), None);
    }

    #[test]
    fn model_defaults_reject_malformed_and_duplicate_routes() {
        for entries in [
            "[{ provider = 'p', model = 'm' }]",
            "[{ provider = '', model = 'm', effort = 'high' }]",
            "[{ provider = 'p', model = ' ', effort = 'high' }]",
            "[{ provider = 'p', model = 'm', effort = '' }]",
            "[{ provider = 'p', model = 'm', effort = 1 }]",
            "[{ provider = 'p', model = 'm', effort = 'high', unknown = true }]",
            "[{ provider = 'p', model = 'm', effort = 'high' }, { provider = 'p', model = 'm', effort = 'low' }]",
        ] {
            assert!(Config::from_user_toml(&format!("model_default_efforts = {entries}")).is_err());
        }
    }
}
