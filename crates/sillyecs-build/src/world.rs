use crate::Name;
use crate::archetype::{Archetype, ArchetypeRef};
use crate::component::ComponentRef;
use crate::ecs::EcsError;
use crate::state::State;
use crate::system::{AccessType, System, SystemPhase, SystemPhaseRef};
use crate::system_scheduler::schedule_systems;
use crate::view::View;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Deref;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    #[serde(skip_deserializing, default)]
    pub id: WorldId,
    pub name: WorldName,
    #[serde(default)]
    pub description: Option<String>,
    /// Whether the world takes user commands. Defaults to `true`. If `false`, the generator emits
    /// a `WorldUserCommandHandler` impl for queues whose user command is
    /// [`Infallible`](core::convert::Infallible), so the user writes none (and can't write one).
    #[serde(default = "default_user_commands")]
    pub user_commands: bool,
    /// Whether the generator emits the Rayon phase runners `par_apply_system_phases` and
    /// `par_apply_system_phase_*` for the world. Defaults to `true`. Set it to `false` when the
    /// game calls only the sequential runners: the parallel runners cost compile time even when
    /// nothing calls them.
    #[serde(default = "default_parallel")]
    pub parallel: bool,
    #[serde(skip_serializing, rename(deserialize = "archetypes"))]
    pub archetypes_refs: Vec<ArchetypeRef>,
    #[serde(skip_deserializing)]
    pub archetypes: Vec<Archetype>,
    #[serde(skip_deserializing)]
    pub systems: Vec<System>,
    /// The states of the world's systems, plus the states the begin and end hooks of
    /// [`Self::phases`] pass.
    #[serde(skip_deserializing)]
    pub states: Vec<State>,
    /// The phases the world runs, in declaration order: each phase with a system of this world,
    /// and each phase in which no world runs a system.
    #[serde(default, skip_deserializing)]
    pub phases: Vec<SystemPhase>,
    /// Whether any of [`Self::phases`] is fixed-time.
    #[serde(default, skip_deserializing)]
    pub any_phase_fixed: bool,
    /// Whether any of [`Self::phases`] runs on request.
    #[serde(default, skip_deserializing)]
    pub any_phase_on_request: bool,
    /// Views whose matching archetypes are all present in this world. Each entry is the view
    /// restricted to the world's own archetypes.
    #[serde(default, skip_deserializing)]
    pub views: Vec<View>,

    /// The systems in scheduling order (based on this world's systems). Ordered by phase name so
    /// that codegen output is deterministic between runs.
    #[serde(default, skip_deserializing)]
    pub scheduled_systems: BTreeMap<SystemPhaseRef, Vec<Vec<System>>>,
    /// The components used in this world (based on this world's archetypes). Ordered by component
    /// and archetype name so that codegen output is deterministic between runs.
    #[serde(default, skip_deserializing)]
    pub components: BTreeMap<ComponentRef, BTreeSet<ArchetypeRef>>,
}

/// Whether a hook gets the state passed, i.e. its access is set and is not [`AccessType::None`].
fn is_used(access: Option<AccessType>) -> bool {
    access.is_some_and(|access| access != AccessType::None)
}

/// The default of [`World::user_commands`]: worlds take user commands unless they opt out.
const fn default_user_commands() -> bool {
    true
}

/// The default of [`World::parallel`]: worlds get the parallel phase runners unless they opt out.
const fn default_parallel() -> bool {
    true
}

impl World {
    pub(crate) fn finish(
        &mut self,
        archetypes: &[Archetype],
        systems: &[System],
        states: &[State],
        phases: &[SystemPhase],
        phases_in_worlds: &HashSet<SystemPhaseRef>,
        views: &[View],
    ) -> Result<(), EcsError> {
        let mut used_systems = HashSet::new();

        for archetype in archetypes {
            if !self.archetypes_refs.iter().any(|a| a.eq(&archetype.name)) {
                continue;
            }

            for component in &archetype.components {
                self.components
                    .entry(component.clone())
                    .and_modify(|set| {
                        set.insert(archetype.name.clone());
                    })
                    .or_insert(BTreeSet::from([archetype.name.clone()]));
            }

            self.archetypes.push(archetype.clone());
            for system in systems
                .iter()
                .filter(|s| s.affected_archetype_ids.contains(&archetype.id))
            {
                if used_systems.insert(system.name.clone()) {
                    self.systems.push(system.clone());
                }
            }
        }

        self.scope_systems();
        self.select_phases(phases, phases_in_worlds);
        self.collect_states(states);

        let world_phases = self.phases.clone();
        self.scheduled_systems(&world_phases)?;
        if !self.systems.is_empty() {
            debug_assert_ne!(
                self.scheduled_systems.len(),
                0,
                "Some systems should be scheduled"
            );
        }

        let world_archetypes: HashSet<&ArchetypeRef> = self.archetypes_refs.iter().collect();
        for view in views {
            let mut narrowed = view.clone();
            let mut kept_archetypes = Vec::new();
            let mut kept_ids = Vec::new();
            for (archetype_name, archetype_id) in view
                .archetypes
                .iter()
                .zip(view.archetype_ids.iter().copied())
            {
                if world_archetypes.contains(archetype_name) {
                    kept_archetypes.push(archetype_name.clone());
                    kept_ids.push(archetype_id);
                }
            }

            if kept_archetypes.is_empty() {
                continue;
            }

            narrowed.archetype_count = kept_archetypes.len();
            narrowed.archetypes = kept_archetypes;
            narrowed.archetype_ids = kept_ids;
            self.views.push(narrowed);
        }

        Ok(())
    }

    /// Narrows the per-world fields of each system in [`Self::systems`] to the world's archetypes.
    ///
    /// The system's own [`System::affected_archetypes`] stay as they are. The shared system trait
    /// takes one slice per affected archetype, so the world fills the slot of an absent archetype
    /// with an empty slice.
    fn scope_systems(&mut self) {
        let world_archetypes: HashSet<&ArchetypeRef> = self.archetypes_refs.iter().collect();
        for system in &mut self.systems {
            system.world_archetype_slots = system
                .affected_archetypes
                .iter()
                .map(|archetype| {
                    world_archetypes
                        .contains(archetype)
                        .then(|| archetype.clone())
                })
                .collect();
            system.world_archetypes = system
                .world_archetype_slots
                .iter()
                .flatten()
                .cloned()
                .collect();
            for read in &mut system.reads {
                read.in_world = world_archetypes.contains(&read.archetype);
            }
        }
    }

    /// Selects the phases the world runs into [`Self::phases`], in declaration order.
    ///
    /// The world runs a phase if one of its systems runs in it. It also runs a phase in which no
    /// world runs a system, so a phase that only fires events stays in every world. With one
    /// world, the world runs every phase.
    ///
    /// `phases_in_worlds` holds the phases in which any world runs a system.
    fn select_phases(
        &mut self,
        phases: &[SystemPhase],
        phases_in_worlds: &HashSet<SystemPhaseRef>,
    ) {
        self.phases = phases
            .iter()
            .filter(|phase| {
                !phases_in_worlds.contains(&phase.name)
                    || self.systems.iter().any(|s| s.phase == phase.name)
            })
            .cloned()
            .collect();
        self.any_phase_fixed = self.phases.iter().any(|phase| phase.fixed);
        self.any_phase_on_request = self.phases.iter().any(|phase| phase.on_request);
    }

    /// Collects the states of the world's systems and phases into [`Self::states`].
    ///
    /// The order is: the states of the systems in [`Self::systems`] order, then the states the
    /// phase begin and end hooks pass. A phase state that no hook passes is not added. A state that
    /// is not declared is skipped; the generated code then fails to compile.
    fn collect_states(&mut self, states: &[State]) {
        let system_states = self.systems.iter().flat_map(|system| &system.states);
        let phase_states = self
            .phases
            .iter()
            .flat_map(|phase| &phase.states)
            .filter(|state| is_used(state.begin_phase) || is_used(state.end_phase));

        let mut used_states = HashSet::new();
        for state_use in system_states.chain(phase_states) {
            if !used_states.insert(state_use.name.clone()) {
                continue;
            }

            if let Some(state) = states.iter().find(|s| s.name.eq(&state_use.name)) {
                self.states.push(state.clone());
            }
        }
    }

    pub(crate) fn scheduled_systems(&mut self, phases: &[SystemPhase]) -> Result<(), EcsError> {
        let mut phase_groups = BTreeMap::new();
        for phase in phases {
            let systems_in_group: Vec<_> = self
                .systems
                .iter()
                .filter(|s| s.phase == phase.name)
                .cloned()
                .collect();
            let groups = schedule_systems(&systems_in_group)?;
            let scheduled_systems: Vec<_> = groups
                .into_iter()
                .map(|group| {
                    group
                        .iter()
                        .map(|&system| {
                            self.systems
                                .iter()
                                .find(|s| s.id == system)
                                .expect("Failed to find system")
                        })
                        .cloned()
                        .collect()
                })
                .collect();
            phase_groups.insert(phase.name.clone(), scheduled_systems);
        }

        self.scheduled_systems = phase_groups;
        Ok(())
    }
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct WorldId(pub(crate) u64);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct WorldName(pub(crate) Name);

impl Deref for WorldName {
    type Target = Name;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'de> Deserialize<'de> for WorldName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let type_name = String::deserialize(deserializer)?;
        Ok(Self(Name::new(type_name, "World")))
    }
}
