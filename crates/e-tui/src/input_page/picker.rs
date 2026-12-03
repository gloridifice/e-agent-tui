use std::collections::HashMap;

use e_runtime::BackendId;

use super::*;
use crate::model_picker::{ModelDiscovery, ModelRouteIntent, ModelRouteTarget};

pub(crate) const BACKENDS: [BackendId; 4] = [
    BackendId::Pi,
    BackendId::Dsh,
    BackendId::Codex,
    BackendId::Antigravity,
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Column {
    Agent,
    Provider,
    Model,
}

pub struct ModelPicker {
    discovery: HashMap<BackendId, ModelDiscovery>,
    live_providers: Vec<ModelProvider>,
    pub(crate) current_backend: BackendId,
    pub(crate) current_target: Option<ModelRouteTarget>,
    pub(crate) detached: bool,
    pub(crate) backend: BackendId,
    pub(crate) column: Column,
    pub(crate) providers: Vec<ModelProvider>,
    pub(crate) provider: Option<String>,
    pub(crate) model: Option<String>,
    // None = browsing models; Some(None) = no explicit effort.
    pub(crate) effort: Option<Option<String>>,
}

impl ModelPicker {
    pub(crate) fn new(
        discovery: HashMap<BackendId, ModelDiscovery>,
        current_backend: BackendId,
        current_target: Option<ModelRouteTarget>,
        detached: bool,
        live_providers: Vec<ModelProvider>,
    ) -> Self {
        let (provider, model) = match &current_target {
            Some(ModelRouteTarget::Exact(route)) => {
                (Some(route.provider.clone()), Some(route.model.clone()))
            }
            _ => (None, None),
        };
        let mut page = Self {
            discovery,
            live_providers,
            current_backend,
            current_target,
            detached,
            backend: current_backend,
            column: Column::Agent,
            providers: Vec::new(),
            provider,
            model,
            effort: None,
        };
        page.refresh();
        page
    }

    pub(crate) fn status(&self, backend: BackendId) -> &ModelDiscovery {
        static LIVE: ModelDiscovery = ModelDiscovery::Available {
            providers: Vec::new(),
            note: None,
        };
        let status = self
            .discovery
            .get(&backend)
            .unwrap_or(&ModelDiscovery::Checking);
        if !self.detached
            && backend == self.current_backend
            && !self.live_providers.is_empty()
            && !matches!(status, ModelDiscovery::Available { .. })
        {
            &LIVE
        } else {
            status
        }
    }

    fn providers_for(&self, backend: BackendId) -> Vec<ModelProvider> {
        let mut providers = match self.status(backend) {
            ModelDiscovery::Available { providers, .. } => providers.clone(),
            _ => Vec::new(),
        };
        if backend == self.current_backend && !self.detached {
            for live in &self.live_providers {
                if let Some(provider) = providers.iter_mut().find(|item| item.id == live.id) {
                    provider.name.clone_from(&live.name);
                    for live_model in &live.models {
                        if let Some(model) =
                            provider.models.iter_mut().find(|m| m.id == live_model.id)
                        {
                            *model = live_model.clone();
                        } else {
                            provider.models.push(live_model.clone());
                        }
                    }
                } else {
                    providers.push(live.clone());
                }
            }
        }
        providers.retain(|provider| !provider.models.is_empty());
        providers
    }

    pub(crate) fn publish(&mut self, backend: BackendId, status: ModelDiscovery) {
        self.discovery.insert(backend, status);
        if self.backend == backend {
            self.refresh();
        }
    }

    pub(crate) fn publish_live(
        &mut self,
        providers: Vec<ModelProvider>,
        current: Option<ModelSelection>,
    ) {
        self.live_providers = providers;
        self.current_target = current.map(ModelRouteTarget::Exact);
        if self.backend == self.current_backend {
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.providers = self.providers_for(self.backend);
        let previous = self.model.clone();
        if !self
            .providers
            .iter()
            .any(|p| Some(&p.id) == self.provider.as_ref())
        {
            if self.provider.is_some() || (self.column == Column::Model && !self.backend_default())
            {
                self.column = Column::Agent;
            }
            self.provider = self.providers.first().map(|p| p.id.clone());
            self.model = None;
        }
        if !self
            .models()
            .iter()
            .any(|m| Some(&m.id) == self.model.as_ref())
        {
            if previous.is_some() && self.column == Column::Model {
                self.column = Column::Agent;
            }
            self.model = self.models().first().map(|m| m.id.clone());
        }
        if self.column == Column::Provider && !self.show_providers() {
            self.column = Column::Agent;
        }
        if self.effort.as_ref().is_some_and(|id| {
            self.efforts().is_empty()
                || id
                    .as_ref()
                    .is_some_and(|id| self.efforts().iter().all(|e| e.id != *id))
        }) {
            self.column = Column::Agent;
        }
        if self.column != Column::Model {
            self.effort = None;
        }
    }

    pub(crate) fn show_providers(&self) -> bool {
        self.providers.len() > 1
    }

    pub(crate) fn models(&self) -> &[crate::agent::ModelDescriptor] {
        self.providers
            .iter()
            .find(|p| Some(&p.id) == self.provider.as_ref())
            .map(|p| p.models.as_slice())
            .unwrap_or_default()
    }

    pub(crate) fn selected_model(&self) -> Option<&crate::agent::ModelDescriptor> {
        self.models()
            .iter()
            .find(|m| Some(&m.id) == self.model.as_ref())
    }

    pub(crate) fn efforts(&self) -> &[ReasoningEffort] {
        self.selected_model()
            .and_then(|model| model.reasoning.as_ref())
            .map(|reasoning| reasoning.efforts.as_slice())
            .unwrap_or_default()
    }

    pub(crate) fn backend_default(&self) -> bool {
        self.providers.is_empty()
            && matches!(self.status(self.backend), ModelDiscovery::Available { .. })
    }

    fn move_column(&mut self, right: bool) {
        self.column = match (self.column, right) {
            (Column::Agent, true) if self.show_providers() => Column::Provider,
            (Column::Agent | Column::Provider, true)
                if self.model.is_some() || self.backend_default() =>
            {
                Column::Model
            }
            (Column::Model, false) if self.show_providers() => Column::Provider,
            (Column::Model | Column::Provider, false) => Column::Agent,
            (column, _) => column,
        };
    }

    fn move_row(&mut self, down: bool) {
        if let Some(effort) = &self.effort {
            let choices = self.efforts();
            let index = effort
                .as_ref()
                .and_then(|id| choices.iter().position(|e| e.id == *id))
                .map_or(0, |i| i + 1);
            let next = step(index, choices.len() + 1, down);
            self.effort = Some(next.checked_sub(1).map(|i| choices[i].id.clone()));
            return;
        }
        match self.column {
            Column::Agent => {
                let index = BACKENDS
                    .iter()
                    .position(|backend| *backend == self.backend)
                    .expect("registered backend");
                let backend = BACKENDS[step(index, BACKENDS.len(), down)];
                if self.backend != backend {
                    self.backend = backend;
                    (self.provider, self.model) = match &self.current_target {
                        Some(ModelRouteTarget::Exact(route)) if backend == self.current_backend => {
                            (Some(route.provider.clone()), Some(route.model.clone()))
                        }
                        _ => (None, None),
                    };
                    self.refresh();
                }
            }
            Column::Provider => {
                if let Some(index) = self
                    .providers
                    .iter()
                    .position(|p| Some(&p.id) == self.provider.as_ref())
                {
                    let next = &self.providers[step(index, self.providers.len(), down)];
                    self.provider = Some(next.id.clone());
                    self.model = next.models.first().map(|m| m.id.clone());
                }
            }
            Column::Model => {
                if let Some(index) = self
                    .models()
                    .iter()
                    .position(|m| Some(&m.id) == self.model.as_ref())
                {
                    self.model = Some(
                        self.models()[step(index, self.models().len(), down)]
                            .id
                            .clone(),
                    );
                }
            }
        }
    }

    pub(super) fn handle_input(&mut self, key: MappedKey, config: &mut Config) -> PageOutcome {
        match key {
            Command(Action::Close) => return PageOutcome::close(),
            Command(Action::Back | Action::MoveLeft) if self.effort.is_some() => self.effort = None,
            Command(Action::Back) => return PageOutcome::close(),
            Command(Action::Confirm) => return self.confirm(config),
            MappedKey::MarkModel(letter)
                if self.column == Column::Model && self.effort.is_none() =>
            {
                if let (Some(provider), Some(model)) = (&self.provider, self.selected_model()) {
                    config.toggle_route_mark(letter, self.backend, provider, &model.id);
                    return PageOutcome {
                        close: false,
                        effects: vec![PageEffect::ConfigChanged],
                    };
                }
            }
            MappedKey::SelectModel(letter) if self.effort.is_none() => {
                return self.select_mark(letter, config)
            }
            _ => match direction_from_input(key) {
                Some(Direction::Up) => self.move_row(false),
                Some(Direction::Down) => self.move_row(true),
                Some(Direction::Left) => self.move_column(false),
                Some(Direction::Right) if self.effort.is_none() => self.move_column(true),
                _ => {}
            },
        }
        PageOutcome::default()
    }

    fn confirm(&mut self, config: &Config) -> PageOutcome {
        if self.column != Column::Model {
            self.move_column(true);
            return PageOutcome::default();
        }
        if self.backend_default() {
            return select_route(self.backend, ModelRouteTarget::BackendDefault);
        }
        let (Some(provider), Some(model)) = (&self.provider, self.selected_model()) else {
            return PageOutcome::default();
        };
        if let Some(effort) = &self.effort {
            return select_model(self.backend, provider, &model.id, effort.clone());
        }
        if self.efforts().is_empty() {
            return select_model(self.backend, provider, &model.id, None);
        }
        self.effort = Some(configured_effort(config, self.backend, provider, model));
        PageOutcome::default()
    }

    fn select_mark(&self, letter: char, config: &Config) -> PageOutcome {
        if let Some((backend, mark)) = config.marked_route(letter) {
            for provider in self
                .providers_for(backend)
                .into_iter()
                .filter(|p| p.id == mark.provider)
            {
                if let Some(model) = provider.models.iter().find(|m| m.id == mark.model) {
                    return select_model(
                        backend,
                        &provider.id,
                        &model.id,
                        configured_effort(config, backend, &provider.id, model),
                    );
                }
            }
        }
        PageOutcome::default()
    }
}

fn configured_effort(
    config: &Config,
    backend: BackendId,
    provider: &str,
    model: &crate::agent::ModelDescriptor,
) -> Option<String> {
    config.route_effort(backend, provider, model)
}

fn step(index: usize, len: usize, down: bool) -> usize {
    if down {
        (index + 1).min(len.saturating_sub(1))
    } else {
        index.saturating_sub(1)
    }
}

fn select_model(
    backend: BackendId,
    provider: &str,
    model: &str,
    effort: Option<String>,
) -> PageOutcome {
    select_route(
        backend,
        ModelRouteTarget::Exact(ModelSelection {
            provider: provider.to_owned(),
            model: model.to_owned(),
            reasoning_effort: effort,
        }),
    )
}

fn select_route(backend: BackendId, target: ModelRouteTarget) -> PageOutcome {
    PageOutcome {
        close: true,
        effects: vec![PageEffect::SelectModelRoute(ModelRouteIntent {
            backend,
            target,
        })],
    }
}
