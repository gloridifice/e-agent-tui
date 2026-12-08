use e_runtime::{
    agent::{ModelProvider, ModelSelection},
    BackendId,
};

/// Independent, read-only availability discovery, not a binding or quota check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ModelDiscovery {
    #[default]
    Checking,
    Available {
        providers: Vec<ModelProvider>,
        /// Safe user-facing detail, e.g. why the catalog could not be listed.
        note: Option<String>,
    },
    Cached {
        providers: Vec<ModelProvider>,
        refresh_error: Option<String>,
    },
    Unavailable {
        reason: String,
    },
}

impl ModelDiscovery {
    pub fn providers(&self) -> &[ModelProvider] {
        match self {
            Self::Available { providers, .. } | Self::Cached { providers, .. } => providers,
            Self::Checking | Self::Unavailable { .. } => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRouteIntent {
    pub backend: BackendId,
    pub target: ModelRouteTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelRouteTarget {
    Exact(ModelSelection),
    BackendDefault,
}
