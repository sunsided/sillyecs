//! The error of spawning a second entity into a singleton archetype.

use crate::EntityId;

/// A singleton archetype already holds its one entity, so the spawn was refused.
///
/// Returned by the generated `spawn_<archetype>` and `spawn_<archetype>_with` functions of
/// archetypes declared with `singleton: true`. Despawn [`Self::existing`] first to spawn a new
/// entity in its place.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct SingletonExists {
    /// The entity the singleton archetype already holds.
    pub existing: EntityId,
}

impl core::fmt::Display for SingletonExists {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "Failed to spawn into a singleton archetype that already holds entity {}",
            self.existing
        )
    }
}

impl core::error::Error for SingletonExists {}

#[cfg(test)]
mod tests {
    use super::*;

    /// The message names the entity that blocks the spawn.
    #[test]
    fn display_names_the_existing_entity() {
        let existing = EntityId::new();
        let message = SingletonExists { existing }.to_string();
        assert!(
            message.ends_with(&format!("entity {existing}")),
            "{message}"
        );
    }
}
