use crate::archetype::{Archetype, ArchetypeId, ArchetypeRef};
use crate::component::{Component, ComponentId};
use crate::paths::TypePaths;
use crate::state::State;
use crate::system::{FixedTiming, System, SystemId, SystemPhase, SystemPhaseRef, SystemRead};
use crate::view::View;
use crate::world::{World, WorldId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ecs {
    /// The components.
    pub components: Vec<Component>,
    /// The archetypes.
    pub archetypes: Vec<Archetype>,
    /// The system phases.
    pub phases: Vec<SystemPhase>,
    /// Indicates whether any phase has fixed-time steps.
    #[serde(default, skip_deserializing)]
    pub any_phase_fixed: bool,
    /// Indicates whether any phase os conditional.
    #[serde(default, skip_deserializing)]
    pub any_phase_on_request: bool,
    /// The systems.
    pub systems: Vec<System>,
    /// The worlds.
    pub worlds: Vec<World>,
    /// The user states.
    #[serde(default)]
    pub states: Vec<State>,
    /// Named component views shared across archetypes.
    #[serde(default)]
    pub views: Vec<View>,
    /// Allow the generation of unsafe code.
    #[serde(default)]
    pub allow_unsafe: bool,
    /// Where the generated code finds the user-defined types.
    #[serde(default)]
    pub paths: TypePaths,
}

impl Ecs {
    pub(crate) fn finish(&mut self) -> Result<(), EcsError> {
        self.assign_ids()?;
        self.paths.finish()?;

        let cloned_archetypes = self.archetypes.clone();
        for archetype in &mut self.archetypes {
            archetype.finish(&self.components, &cloned_archetypes);
        }

        for system in &mut self.systems {
            system.finish(&self.archetypes, &self.paths);
        }

        for component in &mut self.components {
            component.finish(&self.archetypes, &self.systems);
        }

        for view in &mut self.views {
            view.finish(&self.components, &self.archetypes);
        }

        for state in &mut self.states {
            state.finish(&self.systems);
        }

        for phase in &mut self.phases {
            phase.finish();
            self.any_phase_fixed |= phase.fixed;
            self.any_phase_on_request |= phase.on_request;
        }

        let phases_in_worlds = self.phases_in_worlds();
        for world in &mut self.worlds {
            world.finish(
                &self.archetypes,
                &self.systems,
                &self.states,
                &self.phases,
                &phases_in_worlds,
                &self.views,
            )?;
        }

        Ok(())
    }

    /// Returns the phases in which at least one world runs a system.
    ///
    /// A world runs a system if the system iterates one of the world's archetypes.
    fn phases_in_worlds(&self) -> HashSet<SystemPhaseRef> {
        let world_archetypes: HashSet<&ArchetypeRef> = self
            .worlds
            .iter()
            .flat_map(|world| &world.archetypes_refs)
            .collect();

        self.systems
            .iter()
            .filter(|system| {
                system
                    .affected_archetypes
                    .iter()
                    .any(|archetype| world_archetypes.contains(archetype))
            })
            .map(|system| system.phase.clone())
            .collect()
    }

    /// Assigns deterministic, per-`Ecs` IDs to components, archetypes, systems, and worlds in
    /// their order of declaration. IDs start at `1` so they remain valid for the
    /// `NonZeroU64`-backed constants the templates emit, and they are a pure function of the
    /// input YAML (no global process-wide counters).
    ///
    /// `ComponentId`, `ArchetypeId`, and `SystemId` are emitted as `#[repr(u32)]` enum
    /// discriminants in generated code, so the count for each kind must fit in `u32`. The check
    /// is done here so a too-large input fails fast with a clear error instead of producing
    /// invalid Rust that fails to compile with a confusing out-of-range discriminant message.
    fn assign_ids(&mut self) -> Result<(), EcsError> {
        check_u32_capacity("components", self.components.len())?;
        check_u32_capacity("archetypes", self.archetypes.len())?;
        check_u32_capacity("systems", self.systems.len())?;

        for (index, component) in self.components.iter_mut().enumerate() {
            component.id = ComponentId(index as u64 + 1);
        }
        for (index, archetype) in self.archetypes.iter_mut().enumerate() {
            archetype.id = ArchetypeId(index as u64 + 1);
        }
        for (index, system) in self.systems.iter_mut().enumerate() {
            system.id = SystemId(index as u64 + 1);
        }
        for (index, world) in self.worlds.iter_mut().enumerate() {
            world.id = WorldId(index as u64 + 1);
        }

        Ok(())
    }
}

fn check_u32_capacity(kind: &'static str, count: usize) -> Result<(), EcsError> {
    if count > u32::MAX as usize {
        return Err(EcsError::TooManyIds { kind, count });
    }
    Ok(())
}

#[derive(thiserror::Error, Debug)]
pub enum EcsError {
    #[error("Failed to parse the ECS definition: {0}")]
    InvalidDefinition(#[from] serde_yaml::Error),
    /// The NOVA configuration is not valid NOVA text or does not match the schema.
    #[cfg(feature = "nova")]
    #[error("Failed to parse the NOVA ECS definition: {0}")]
    InvalidNovaDefinition(#[from] novafile_serde::Error),
    /// The NOVA configuration could not be read.
    #[cfg(feature = "nova")]
    #[error("Failed to read the ECS definition: {0}")]
    ReadFailed(#[from] std::io::Error),
    #[error("Component '{0}' is defined more than once.")]
    DuplicateComponentDefinition(String),
    #[error("Component '{0}' in archetype '{1}' is not defined in the ECS components.")]
    MissingComponentInArchetype(String, String),
    #[error("Component '{0}' in archetype '{1}' is referenced more than once.")]
    DuplicateComponentInArchetype(String, String),
    #[error("Component '{0}' in system '{1}' is not defined in the ECS components.")]
    MissingComponentInSystem(String, String),
    #[error("Component '{0}' in system '{1}' is referenced more than once.")]
    DuplicateComponentInSystem(String, String),
    #[error("Duplicate archetype '{0}' and '{1}'")]
    DuplicateArchetype(String, String),
    #[error("System '{0}' is defined more than once.")]
    DuplicateSystem(String),
    /// Phase `{0}` is declared more than once. Phase names become enum variants, constants and
    /// method names in the generated code, so a duplicate would only surface later as a
    /// confusing compile error.
    #[error("Phase '{0}' is defined more than once.")]
    DuplicatePhase(String),
    /// World `{0}` is declared more than once. World names become generated type names, so a
    /// duplicate would only surface later as a confusing compile error.
    #[error("World '{0}' is defined more than once.")]
    DuplicateWorld(String),
    #[error("Failed to process template: {0}")]
    TemplateError(#[from] minijinja::Error),
    #[error("System {0} requires components not covered by any archetype.")]
    NoMatchingArchetypeForSystem(String),
    /// System `{0}` declares no `inputs`, no `outputs` and no `entities: true`, so there is
    /// nothing for its generated per-entity loop to iterate.
    #[error(
        "System {0} has no inputs, outputs or entities to iterate. Declare at least one component or set `entities: true`."
    )]
    SystemWithoutComponents(String),
    #[error("Promotion of archetype '{0}' to itself is not allowed.")]
    PromotionToSelf(String),
    #[error(
        "Archetype '{0}' promotes to singleton archetype '{1}', which would move all its entities into an archetype that holds at most one."
    )]
    PromotionToSingleton(String, String),
    #[error("System {1} uses undefined phase '{0}'.")]
    MissingPhase(String, String),
    /// Phase `{0}` is both `manual` and fixed-time. A manual phase only runs through its
    /// `apply_system_phase_*` entry point, which executes one step and never drives the
    /// fixed-time accumulator, so the `fixed` setting would silently have no effect.
    #[error(
        "Phase '{0}' is marked both `manual` and `fixed`. A manual phase runs exactly one step per call and ignores the fixed-time accumulator; remove one of the two settings."
    )]
    ManualFixedPhase(String),
    /// Phase `{0}` is both `manual` and `on_request`. The request flag is only consumed by
    /// `apply_system_phases` / `par_apply_system_phases`, which skip manual phases, so
    /// requesting the phase would silently do nothing.
    #[error(
        "Phase '{0}' is marked both `manual` and `on_request`. Requests are only serviced by `apply_system_phases`, which skips manual phases; remove one of the two settings."
    )]
    ManualOnRequestPhase(String),
    /// Phase `{0}` has a `fixed` step that is zero, negative, infinite or NaN. Such a step
    /// would make the fixed-time loop run forever or emit code that does not compile.
    #[error(
        "Phase '{0}' has an invalid `fixed` step; use a positive, finite timing such as `60 Hz` or `0.01666 s`."
    )]
    InvalidFixedTiming(String),
    #[error("World {0} uses no archetypes.")]
    WorldWithoutArchetypes(String),
    #[error("World {1} uses undefined archetype {0}.")]
    MissingArchetypeInWorld(String, String),
    #[error("A cycle was detected in the system run order: {}.", .0.join(" -> "))]
    CycleDetectedBetweenSystems(Vec<String>),
    #[error("A cycle was detected in the system run order (run_after edges).")]
    CycleDetectedInSystemRunOrder,
    #[error("System {1} depends on undefined system {0}.")]
    MissingSystemDependency(String, String),
    #[error(
        "System {system} (phase '{system_phase}') has a run_after dependency on system {dependency} in phase '{dependency_phase}'. Cross-phase run_after edges have no effect; inter-phase ordering is enforced by phase order itself. Remove the dependency or move both systems into the same phase."
    )]
    CrossPhaseRunAfter {
        system: String,
        system_phase: String,
        dependency: String,
        dependency_phase: String,
    },
    #[error(
        "A cycle was detected in the system run order (run_after edges): System {0} depends on itself."
    )]
    SystemDependsOnItself(String),
    #[error("System {1} requires state '{0}' which is not defined.")]
    MissingStateInSystem(String, String),
    /// Phase `phase` uses state `state`, which is not declared in the top-level `states` list.
    #[error("Phase '{phase}' requires state '{state}' which is not defined.")]
    MissingStateInPhase { phase: String, state: String },
    #[error("State '{0}' is defined multiple times.")]
    StateDefinedMultipleTimes(String),
    #[error(
        "Too many {kind}: {count} declared, but generated `#[repr(u32)]` IDs only support up to {max}.",
        max = u32::MAX
    )]
    TooManyIds { kind: &'static str, count: usize },
    #[error("View '{0}' is defined more than once.")]
    DuplicateView(String),
    #[error("Component '{0}' in view '{1}' is not defined in the ECS components.")]
    MissingComponentInView(String, String),
    #[error("Component '{0}' in view '{1}' is referenced more than once.")]
    DuplicateComponentInView(String, String),
    #[error("View '{0}' requires components not covered by any archetype.")]
    NoMatchingArchetypeForView(String),
    #[error("View '{0}' has no components.")]
    ViewWithoutComponents(String),
    #[error("System {system} reads from undefined archetype '{archetype}'.")]
    MissingArchetypeInSystemReads { system: String, archetype: String },
    #[error("System {system} lists archetype '{archetype}' in `reads` more than once.")]
    DuplicateArchetypeInSystemReads { system: String, archetype: String },
    #[error("System {system} reads no components from archetype '{archetype}'.")]
    SystemReadsWithoutComponents { system: String, archetype: String },
    #[error(
        "System {system} reads component '{component}' from archetype '{archetype}', which has no such component."
    )]
    MissingComponentInSystemReads {
        system: String,
        archetype: String,
        component: String,
    },
    #[error(
        "System {system} reads component '{component}' from archetype '{archetype}' more than once."
    )]
    DuplicateComponentInSystemReads {
        system: String,
        archetype: String,
        component: String,
    },
    #[error(
        "System {system} reads component '{component}' from archetype '{archetype}', which it iterates and writes '{component}' in. A column cannot be borrowed shared and mutably at once; use the `outputs` slice instead."
    )]
    AliasingSystemRead {
        system: String,
        archetype: String,
        component: String,
    },
    #[error(
        "Invalid type path for `paths.{key}`: '{path}'. Expected a Rust path such as `{example}`."
    )]
    InvalidTypePath {
        key: &'static str,
        path: String,
        example: &'static str,
    },
}

impl Ecs {
    pub(crate) fn ensure_distinct_archetype_components(&self) -> Result<(), EcsError> {
        let mut archetype_component_sets: HashMap<String, String> = HashMap::new();
        for archetype in &self.archetypes {
            let mut component_set = archetype
                .components
                .iter()
                .map(|c| c.type_name.clone())
                .collect::<Vec<_>>();
            component_set.sort_unstable();
            let component_set = component_set.join("+").to_ascii_lowercase();
            if let Some(duplicate) = archetype_component_sets.get(&component_set) {
                return Err(EcsError::DuplicateArchetype(
                    archetype.name.type_name.clone(),
                    duplicate.clone(),
                ));
            }
            archetype_component_sets
                .insert(component_set.clone(), archetype.name.type_name.clone());

            if archetype.promotions.contains(&archetype.name) {
                return Err(EcsError::PromotionToSelf(archetype.name.type_name.clone()));
            }

            self.ensure_no_promotion_to_singleton(archetype)?;
        }
        Ok(())
    }

    /// Rejects promotions of `archetype` to a singleton archetype: a promotion moves every entity
    /// of the source archetype, which would break the target's limit of one entity.
    fn ensure_no_promotion_to_singleton(&self, archetype: &Archetype) -> Result<(), EcsError> {
        let target = self
            .archetypes
            .iter()
            .find(|target| target.singleton && archetype.promotions.contains(&target.name));
        match target {
            Some(target) => Err(EcsError::PromotionToSingleton(
                archetype.name.type_name.clone(),
                target.name.type_name.clone(),
            )),
            None => Ok(()),
        }
    }

    /// Ensure that all states are valid.
    ///
    /// Names are compared by their generated type name, so `Render` and `RenderState` clash.
    pub(crate) fn ensure_state_consistency(&self) -> Result<(), EcsError> {
        let mut set = HashSet::new();
        for state in &self.states {
            if !set.insert(state.name.type_name.as_str()) {
                return Err(EcsError::StateDefinedMultipleTimes(
                    state.name.type_name_raw.clone(),
                ));
            }
        }
        Ok(())
    }

    /// Ensure that all components used by archetypes are defined in the components vector of the ECS.
    /// Ensures that every phase name is declared only once.
    ///
    /// Runs before [`Ecs::ensure_system_consistency`], so a duplicate phase is reported as such
    /// rather than through a downstream error.
    ///
    /// # Errors
    ///
    /// Returns [`EcsError::DuplicatePhase`] for the first phase whose name was already declared.
    pub(crate) fn ensure_unique_phase_names(&self) -> Result<(), EcsError> {
        let mut seen_names = HashSet::new();
        for phase in &self.phases {
            if !seen_names.insert(&phase.name) {
                return Err(EcsError::DuplicatePhase(phase.name.type_name_raw.clone()));
            }
        }

        Ok(())
    }

    /// Ensures components are declared once and every archetype and system uses declared ones.
    ///
    /// Duplicates are found by their generated type name, so `Position` and
    /// `PositionComponent`, which both become `PositionComponent`, clash.
    pub(crate) fn ensure_component_consistency(&self) -> Result<(), EcsError> {
        let mut defined_components = HashSet::new();
        let mut defined_types = HashSet::new();
        for component in &self.components {
            defined_components.insert(&component.name);
            if !defined_types.insert(component.name.type_name.as_str()) {
                return Err(EcsError::DuplicateComponentDefinition(
                    component.name.type_name.clone(),
                ));
            }
        }

        for archetype in &self.archetypes {
            let mut archetype_components = HashSet::new();
            for component_ref in &archetype.components {
                if !archetype_components.insert(component_ref) {
                    return Err(EcsError::DuplicateComponentInArchetype(
                        component_ref.type_name.clone(),
                        archetype.name.type_name.clone(),
                    ));
                }

                if !defined_components.contains(component_ref) {
                    return Err(EcsError::MissingComponentInArchetype(
                        component_ref.type_name.clone(),
                        archetype.name.type_name.clone(),
                    ));
                }
            }
        }

        for system in &self.systems {
            let mut system_components = HashSet::new();

            // Validate system inputs
            for component_ref in &system.inputs {
                if !system_components.insert(component_ref) {
                    return Err(EcsError::DuplicateComponentInSystem(
                        component_ref.type_name.clone(),
                        system.name.type_name.clone(),
                    ));
                }

                if !defined_components.contains(component_ref) {
                    return Err(EcsError::MissingComponentInSystem(
                        component_ref.type_name.clone(),
                        system.name.type_name.clone(),
                    ));
                }
            }

            // Validate system outputs
            for component_ref in &system.outputs {
                if !system_components.insert(component_ref) {
                    return Err(EcsError::DuplicateComponentInSystem(
                        component_ref.type_name.clone(),
                        system.name.type_name.clone(),
                    ));
                }

                if !defined_components.contains(component_ref) {
                    return Err(EcsError::MissingComponentInSystem(
                        component_ref.type_name.clone(),
                        system.name.type_name.clone(),
                    ));
                }
            }
        }

        Ok(())
    }

    pub(crate) fn ensure_view_consistency(&self) -> Result<(), EcsError> {
        let defined_components: HashSet<_> = self.components.iter().map(|c| &c.name).collect();

        let mut seen_view_names = HashSet::new();
        for view in &self.views {
            if !seen_view_names.insert(view.name.type_name.as_str()) {
                return Err(EcsError::DuplicateView(view.name.type_name_raw.clone()));
            }

            if view.components.is_empty() {
                return Err(EcsError::ViewWithoutComponents(
                    view.name.type_name_raw.clone(),
                ));
            }

            let mut seen_components = HashSet::new();
            for component_ref in &view.components {
                if !seen_components.insert(component_ref) {
                    return Err(EcsError::DuplicateComponentInView(
                        component_ref.type_name.clone(),
                        view.name.type_name_raw.clone(),
                    ));
                }

                if !defined_components.contains(component_ref) {
                    return Err(EcsError::MissingComponentInView(
                        component_ref.type_name.clone(),
                        view.name.type_name_raw.clone(),
                    ));
                }
            }

            let required: HashSet<_> = view.components.iter().collect();
            if !self.archetypes.iter().any(|archetype| {
                archetype
                    .components
                    .iter()
                    .collect::<HashSet<_>>()
                    .is_superset(&required)
            }) {
                return Err(EcsError::NoMatchingArchetypeForView(
                    view.name.type_name_raw.clone(),
                ));
            }
        }

        Ok(())
    }

    /// Ensures that no phase combines `manual` with a setting only the frame loop honours,
    /// and that every phase `states` entry names a declared state.
    ///
    /// Runs on the deserialized input, before [`SystemPhase::finish`] derives
    /// [`SystemPhase::fixed`], so the raw `fixed_input` is checked instead.
    ///
    /// # Errors
    ///
    /// - [`EcsError::ManualFixedPhase`] if a manual phase also sets `fixed`.
    /// - [`EcsError::ManualOnRequestPhase`] if a manual phase also sets `on_request`.
    /// - [`EcsError::MissingStateInPhase`] if a phase uses a state that is not declared.
    /// - [`EcsError::InvalidFixedTiming`] if a phase's `fixed` step is not positive and finite.
    pub(crate) fn ensure_phase_consistency(&self) -> Result<(), EcsError> {
        for phase in &self.phases {
            if !phase.fixed_input.is_valid() {
                return Err(EcsError::InvalidFixedTiming(
                    phase.name.type_name_raw.clone(),
                ));
            }

            for state in &phase.states {
                if !self
                    .states
                    .iter()
                    .any(|ecs_state| ecs_state.name.eq(&state.name))
                {
                    return Err(EcsError::MissingStateInPhase {
                        phase: phase.name.type_name_raw.clone(),
                        state: state.name.type_name_raw.clone(),
                    });
                }
            }
        }

        for phase in self.phases.iter().filter(|phase| phase.manual) {
            if phase.fixed_input != FixedTiming::None {
                return Err(EcsError::ManualFixedPhase(phase.name.type_name_raw.clone()));
            }

            if phase.on_request {
                return Err(EcsError::ManualOnRequestPhase(
                    phase.name.type_name_raw.clone(),
                ));
            }
        }

        Ok(())
    }

    pub(crate) fn ensure_world_consistency(&mut self) -> Result<(), EcsError> {
        let mut seen_names = HashSet::new();
        for world in &self.worlds {
            if !seen_names.insert(world.name.type_name.as_str()) {
                return Err(EcsError::DuplicateWorld(world.name.type_name_raw.clone()));
            }
        }

        for world in &mut self.worlds {
            if world.archetypes_refs.is_empty() {
                return Err(EcsError::WorldWithoutArchetypes(
                    world.name.type_name_raw.clone(),
                ));
            }
            for archetype in &world.archetypes_refs {
                if !self.archetypes.iter().any(|a| a.name.eq(archetype)) {
                    return Err(EcsError::MissingArchetypeInWorld(
                        archetype.type_name_raw.clone(),
                        world.name.type_name_raw.clone(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn ensure_system_consistency(&mut self) -> Result<(), EcsError> {
        // Reject duplicate system names up front. The scheduler relies on names being unique to
        // make its name-based tie-break total (and the `system_phases` HashMap below would
        // otherwise silently collapse duplicates onto the last phase declared).
        let mut seen_names = HashSet::new();
        for system in &self.systems {
            if !seen_names.insert(system.name.type_name.as_str()) {
                return Err(EcsError::DuplicateSystem(system.name.type_name_raw.clone()));
            }
        }

        let system_phases: HashMap<_, _> =
            self.systems.iter().map(|s| (&s.name, &s.phase)).collect();

        for system in &self.systems {
            let required_components: HashSet<_> =
                system.inputs.iter().chain(&system.outputs).collect();

            // Ensure all `run_after` dependencies exist in self.systems
            for dependency in &system.run_after {
                let Some(dep_phase) = system_phases.get(dependency) else {
                    return Err(EcsError::MissingSystemDependency(
                        dependency.type_name_raw.clone(),
                        system.name.type_name.clone(),
                    ));
                };

                if dependency == &system.name {
                    return Err(EcsError::SystemDependsOnItself(
                        system.name.type_name.clone(),
                    ));
                }

                if *dep_phase != &system.phase {
                    return Err(EcsError::CrossPhaseRunAfter {
                        system: system.name.type_name.clone(),
                        system_phase: system.phase.type_name_raw.clone(),
                        dependency: dependency.type_name_raw.clone(),
                        dependency_phase: dep_phase.type_name_raw.clone(),
                    });
                }
            }

            for state in &system.states {
                if !self
                    .states
                    .iter()
                    .any(|ecs_state| ecs_state.name.eq(&state.name))
                {
                    return Err(EcsError::MissingStateInSystem(
                        state.name.type_name_raw.clone(),
                        system.name.type_name.clone(),
                    ));
                }
            }

            if system.inputs.is_empty() && system.outputs.is_empty() && !system.entities {
                return Err(EcsError::SystemWithoutComponents(
                    system.name.type_name.clone(),
                ));
            }
            self.ensure_system_reads(system)?;

            if !self.phases.iter().any(|phase| phase.name.eq(&system.phase)) {
                return Err(EcsError::MissingPhase(
                    system.phase.type_name_raw.clone(),
                    system.name.type_name.clone(),
                ));
            }

            if !self.archetypes.iter().any(|archetype| {
                archetype
                    .components
                    .iter()
                    .collect::<HashSet<_>>()
                    .is_superset(&required_components)
            }) {
                return Err(EcsError::NoMatchingArchetypeForSystem(
                    system.name.type_name.clone(),
                ));
            }
        }
        Ok(())
    }

    /// Validates the `reads` entries of `system`.
    ///
    /// Each entry must name a defined archetype at most once, list at least one component, and
    /// list only components of that archetype, each at most once. A read component must not be
    /// an output of the system when the system also iterates the read archetype: the generated
    /// runner would borrow that column shared (for the read) and mutably (for the output).
    /// Reading an iterated archetype's `inputs` or untouched columns is fine; those are only
    /// borrowed shared, or not at all.
    fn ensure_system_reads(&self, system: &System) -> Result<(), EcsError> {
        let mut seen_archetypes = HashSet::new();
        for read in &system.reads {
            let names = || {
                (
                    system.name.type_name_raw.clone(),
                    read.archetype.type_name_raw.clone(),
                )
            };
            let Some(archetype) = self.archetypes.iter().find(|a| a.name == read.archetype) else {
                let (system, archetype) = names();
                return Err(EcsError::MissingArchetypeInSystemReads { system, archetype });
            };

            if !seen_archetypes.insert(&read.archetype) {
                let (system, archetype) = names();
                return Err(EcsError::DuplicateArchetypeInSystemReads { system, archetype });
            }

            if read.components.is_empty() {
                let (system, archetype) = names();
                return Err(EcsError::SystemReadsWithoutComponents { system, archetype });
            }

            Self::ensure_read_components(system, read, archetype)?;
        }

        Ok(())
    }

    /// Validates the components of one `reads` entry of `system` against the read `archetype`.
    /// See [`Self::ensure_system_reads`].
    fn ensure_read_components(
        system: &System,
        read: &SystemRead,
        archetype: &Archetype,
    ) -> Result<(), EcsError> {
        let iterated = system
            .inputs
            .iter()
            .chain(&system.outputs)
            .all(|component| archetype.components.contains(component));

        let mut seen = HashSet::new();
        for component in &read.components {
            let names = || {
                (
                    system.name.type_name_raw.clone(),
                    read.archetype.type_name_raw.clone(),
                    component.type_name_raw.clone(),
                )
            };
            if !archetype.components.contains(component) {
                let (system, archetype, component) = names();
                return Err(EcsError::MissingComponentInSystemReads {
                    system,
                    archetype,
                    component,
                });
            }

            if !seen.insert(component) {
                let (system, archetype, component) = names();
                return Err(EcsError::DuplicateComponentInSystemReads {
                    system,
                    archetype,
                    component,
                });
            }

            if iterated && system.outputs.contains(component) {
                let (system, archetype, component) = names();
                return Err(EcsError::AliasingSystemRead {
                    system,
                    archetype,
                    component,
                });
            }
        }

        Ok(())
    }
}
