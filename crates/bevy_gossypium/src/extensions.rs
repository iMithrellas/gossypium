use std::collections::BTreeMap;

use bevy::{ecs::system::EntityCommands, prelude::*};

use crate::ReaderSet;

/// An occurrence of a semantic node. Inline bindings share their entity with
/// a [`TextSpan`]. Block bindings have a [`Node`] and accept arbitrary children.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub document: String,
    pub name: String,
    pub value: String,
}

/// Observe globally with `app.add_observer` or locally in an element renderer.
/// The target remains alive until the document or its layout is replaced.
#[derive(EntityEvent, Debug, Clone)]
pub struct BindingActivated {
    pub entity: Entity,
    pub binding: Binding,
}

type Renderer = dyn Fn(&Binding, &mut EntityCommands<'_>) + Send + Sync;

pub(crate) struct Element {
    pub block: bool,
    pub render: Box<Renderer>,
}

#[derive(Resource, Default)]
pub(crate) struct Renderers(pub BTreeMap<String, Element>);

/// Register during app setup. The compiler delivers a semantic kind and payload.
/// Renderers only run on creation. Providers update existing inline entities.
/// For query-based bindings, add a normal system to [`ReaderSet::Bind`].
pub trait ReaderAppExt {
    /// Style, tag or observe an inline span. It starts with the fallback text or payload.
    fn register_inline(
        &mut self,
        name: impl Into<String>,
        renderer: impl Fn(&Binding, &mut EntityCommands<'_>) + Send + Sync + 'static,
    ) -> &mut Self;

    /// Insert a full UI subtree between runs of paragraph text.
    fn register_block(
        &mut self,
        name: impl Into<String>,
        renderer: impl Fn(&Binding, &mut EntityCommands<'_>) + Send + Sync + 'static,
    ) -> &mut Self;

    /// Derive inline text from a Bevy resource. Newly added bindings initialize
    /// even if the resource has been unchanged since before navigation.
    fn provide_text<R: Resource>(
        &mut self,
        name: impl Into<String>,
        provider: impl Fn(&R, &Binding) -> String + Send + Sync + 'static,
    ) -> &mut Self;
}

impl ReaderAppExt for App {
    fn register_inline(
        &mut self,
        name: impl Into<String>,
        renderer: impl Fn(&Binding, &mut EntityCommands<'_>) + Send + Sync + 'static,
    ) -> &mut Self {
        self.world_mut()
            .get_resource_or_init::<Renderers>()
            .0
            .insert(
                name.into(),
                Element {
                    block: false,
                    render: Box::new(renderer),
                },
            );
        self
    }

    fn register_block(
        &mut self,
        name: impl Into<String>,
        renderer: impl Fn(&Binding, &mut EntityCommands<'_>) + Send + Sync + 'static,
    ) -> &mut Self {
        self.world_mut()
            .get_resource_or_init::<Renderers>()
            .0
            .insert(
                name.into(),
                Element {
                    block: true,
                    render: Box::new(renderer),
                },
            );
        self
    }

    fn provide_text<R: Resource>(
        &mut self,
        name: impl Into<String>,
        provider: impl Fn(&R, &Binding) -> String + Send + Sync + 'static,
    ) -> &mut Self {
        let name = name.into();
        self.add_systems(
            Update,
            (move |data: Res<R>, mut nodes: Query<(Ref<Binding>, &mut TextSpan)>| {
                for (binding, mut span) in &mut nodes {
                    if (binding.is_changed() || data.is_changed()) && binding.name == name {
                        let value = provider(&data, &binding);
                        if span.0 != value {
                            span.0 = value;
                        }
                    }
                }
            })
            .in_set(ReaderSet::Bind),
        )
    }
}
