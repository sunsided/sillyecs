use crate::Name;
use crate::component::{Component, ComponentId, ComponentRef};
use core::ops::Deref;
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archetype {
    #[serde(skip_deserializing, default)]
    pub id: ArchetypeId,
    pub name: ArchetypeName,
    #[serde(default)]
    pub description: Option<String>,
    pub components: Vec<ComponentRef>,
    /// Whether the archetype holds at most one entity. Its spawn functions then return
    /// `Result`, and `reads` of it get the one row as an `Option` instead of slices.
    #[serde(default)]
    pub singleton: bool,

    /// The component IDs in ascending order. Available after a call to [`Archetype::finish`](Archetype::finish).
    #[serde(skip_deserializing, default)]
    pub component_ids: Vec<ComponentId>,

    /// The number of components. Available after a call to [`Archetype::finish`](Archetype::finish).
    #[serde(skip_deserializing, default)]
    pub component_count: usize,
}

impl Archetype {
    pub(crate) fn finish(&mut self, components: &[Component]) {
        let mut ids = Vec::new();
        for component in &self.components {
            let id = components
                .iter()
                .find(|c| c.name.type_name == component.type_name)
                .expect("Component not found")
                .id;
            ids.push(id);
        }
        ids.sort_unstable();
        self.component_count = ids.len();
        self.component_ids = ids;
    }
}

pub type ArchetypeRef = ArchetypeName;

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct ArchetypeId(pub(crate) u64);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct ArchetypeName(pub(crate) Name);

impl Deref for ArchetypeName {
    type Target = Name;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'de> Deserialize<'de> for ArchetypeName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let type_name = String::deserialize(deserializer)?;
        Ok(Self(Name::new(type_name, "Archetype")))
    }
}
