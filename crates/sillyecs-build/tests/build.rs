use sillyecs_build::{EcsCode, EcsError};
use std::io::BufReader;

#[test]
fn it_works() {
    let file = include_str!("ecs.yaml");
    let reader = BufReader::new(file.as_bytes());
    EcsCode::generate(reader).expect("Failed to build ECS");
}

/// The `Update` phase in `ecs.yaml` has `on_request: true`, so the world template
/// must emit the conditional-phase helpers (`request_update_phase`,
/// `ConditionalPhaseFlags`, `set_update_requested`, `is_update_requested`) and
/// document them. Regression for issue #32: the doc strings on those helpers were
/// either missing or wrong (the struct doc said "Spawns an entity into the world.").
#[test]
fn on_request_phase_emits_documented_helpers() {
    let file = include_str!("ecs.yaml");
    let reader = BufReader::new(file.as_bytes());
    let code = EcsCode::generate(reader).expect("Failed to build ECS");

    assert!(code.world.contains("struct ConditionalPhaseFlags"));
    assert!(code.world.contains("fn request_update_phase"));
    assert!(code.world.contains("fn set_update_requested"));
    assert!(code.world.contains("fn is_update_requested"));

    // The `Spawn` impls for archetypes legitimately carry "Spawns an entity into the world."
    // The previous ConditionalPhaseFlags doc was a copy of that, immediately above
    // `struct ConditionalPhaseFlags`. Check the new struct doc replaced it there.
    let flags_block_idx = code
        .world
        .find("struct ConditionalPhaseFlags")
        .expect("ConditionalPhaseFlags struct missing");
    let preceding = &code.world[..flags_block_idx];
    let doc_start = preceding
        .rfind("///")
        .expect("ConditionalPhaseFlags struct has no doc comment");
    assert!(
        !preceding[doc_start..].contains("Spawns an entity into the world."),
        "stale ConditionalPhaseFlags doc comment leaked into generated output"
    );
    assert!(
        code.world.contains("Single-consumer request flags"),
        "ConditionalPhaseFlags doc block missing from generated output"
    );
    assert!(
        code.world.contains("Requests execution of"),
        "request_X_phase doc block missing from generated output"
    );
}

/// Regression for the codegen bug where a `SystemPhase` `states:` entry that omits any of the
/// per-lifecycle access hooks caused the templates to emit
/// `todo!("Invalid state use in ECS construction"),` in parameter lists, producing invalid Rust.
/// `SystemPhase::finish` now fills missing hooks from `default`, mirroring `System`.
#[test]
fn phase_state_with_partial_hooks_does_not_emit_invalid_rust() {
    const YAML: &str = r#"
states:
  - name: Renderer
components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Render
    manual: true
    states:
      - use: Renderer
        default: write   # all per-hook accesses default to write; none are spelled out
systems:
  - name: Move
    phase: Render
    outputs: [Position]
"#;

    let reader = BufReader::new(YAML.as_bytes());
    let code = EcsCode::generate(reader).expect("Failed to build ECS");

    for (name, snippet) in [
        ("components", &code.components),
        ("archetypes", &code.archetypes),
        ("systems", &code.systems),
        ("world", &code.world),
    ] {
        assert!(
            !snippet.contains("Invalid state use in ECS construction"),
            "{name} output contained the unreachable `todo!` arm, which means a phase-state \
             hook was left unset at codegen time"
        );
    }
}

/// Regression for issue #25: previously, `ArchetypeId`, `SystemId`, `WorldId`, and `ComponentId`
/// were assigned by process-wide `AtomicU64` counters in the build crate, which made successive
/// `EcsCode::generate` calls in the same process emit *different* numeric IDs for the same input
/// YAML. IDs are now assigned per-`Ecs` from the deserialization order, so two generations from
/// the same YAML must produce byte-identical output.
#[test]
fn ids_are_deterministic_across_generate_calls() {
    const YAML: &str = r#"
components:
  - name: Position
  - name: Velocity
archetypes:
  - name: Particle
    components: [Position, Velocity]
  - name: Static
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle, Static]
  - name: Secondary
    archetypes: [Particle]
phases:
  - name: Update
systems:
  - name: Move
    phase: Update
    inputs: [Velocity]
    outputs: [Position]
  - name: Settle
    phase: Update
    inputs: [Position]
"#;

    let first = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("first generate");
    let second = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("second generate");

    assert_eq!(
        first.components, second.components,
        "component IDs / generated component module drifted between generate() calls"
    );
    assert_eq!(
        first.archetypes, second.archetypes,
        "archetype IDs / generated archetype module drifted between generate() calls"
    );
    assert_eq!(
        first.systems, second.systems,
        "system IDs / generated system module drifted between generate() calls"
    );
    assert_eq!(
        first.world, second.world,
        "world IDs / generated world module drifted between generate() calls"
    );
}

/// Regression for issue #27: per-tick `Box::new(&self.archetypes)` heap allocation was emitted in
/// preflight/postflight call sites of systems with `lookup:` entries. The trait method now takes
/// `&dyn XComponentLookup` directly and the call sites pass `&self.archetypes` without boxing.
#[test]
fn lookup_methods_take_bare_reference_not_box() {
    const YAML: &str = r#"
components:
  - name: Position
  - name: Velocity
archetypes:
  - name: Particle
    components: [Position, Velocity]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
systems:
  - name: Move
    phase: Update
    inputs: [Velocity]
    outputs: [Position]
    lookup: [Position]
    preflight: true
    postflight: true
"#;

    let reader = BufReader::new(YAML.as_bytes());
    let code = EcsCode::generate(reader).expect("Failed to build ECS");

    assert!(
        !code.systems.contains("Box<&dyn"),
        "trait method must not wrap lookup reference in Box"
    );
    assert!(
        !code.world.contains("Box::new(&self.archetypes)"),
        "preflight/postflight call sites must not allocate a Box around &self.archetypes"
    );
    assert!(
        code.systems.contains("&dyn MoveComponentLookup"),
        "trait method should accept &dyn MoveComponentLookup directly"
    );
    assert!(
        code.world.contains("&self.archetypes,"),
        "preflight/postflight call sites should pass &self.archetypes directly"
    );
}

/// Regression for issue #28: a `run_after` edge that points at a system in a different phase
/// used to pass validation silently and then be dropped by the per-phase scheduler. It must be
/// rejected at build time so the misconfiguration is visible to the user.
#[test]
fn cross_phase_run_after_is_rejected() {
    const YAML: &str = r#"
components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
  - name: Render
    manual: true
systems:
  - name: Tick
    phase: Update
    outputs: [Position]
  - name: Draw
    phase: Render
    run_after: [Tick]
    inputs: [Position]
"#;

    let reader = BufReader::new(YAML.as_bytes());
    let err = match EcsCode::generate(reader) {
        Ok(_) => panic!("cross-phase run_after must fail"),
        Err(e) => e,
    };
    match err {
        EcsError::CrossPhaseRunAfter {
            system,
            system_phase,
            dependency,
            dependency_phase,
        } => {
            assert_eq!(system, "DrawSystem");
            assert_eq!(system_phase, "Render");
            assert_eq!(dependency, "Tick");
            assert_eq!(dependency_phase, "Update");
        }
        other => panic!("expected CrossPhaseRunAfter, got {other:?}"),
    }
}

/// Builds a minimal ECS whose only phase, `Draw`, carries the given extra phase settings.
fn generate_with_draw_phase(settings: &str) -> Result<EcsCode, EcsError> {
    let yaml = format!(
        r#"
components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Draw
{settings}
systems:
  - name: Render
    phase: Draw
    inputs: [Position]
"#
    );

    EcsCode::generate(BufReader::new(yaml.as_bytes()))
}

/// Issue #91: a manual phase runs one step per direct call and never drives the fixed-time
/// accumulator, so `fixed` on a manual phase would silently do nothing.
#[test]
fn manual_fixed_phase_is_rejected() {
    let Err(err) = generate_with_draw_phase("    manual: true\n    fixed: 60Hz") else {
        panic!("manual + fixed phase must fail");
    };

    match err {
        EcsError::ManualFixedPhase(name) => assert_eq!(name, "Draw"),
        other => panic!("expected ManualFixedPhase, got {other:?}"),
    }
}

/// The request flag of an `on_request` phase is only read by `apply_system_phases`, which
/// skips manual phases, so `request_*_phase()` on a manual phase would silently do nothing.
#[test]
fn manual_on_request_phase_is_rejected() {
    let Err(err) = generate_with_draw_phase("    manual: true\n    on_request: true") else {
        panic!("manual + on_request phase must fail");
    };

    match err {
        EcsError::ManualOnRequestPhase(name) => assert_eq!(name, "Draw"),
        other => panic!("expected ManualOnRequestPhase, got {other:?}"),
    }
}

/// Issue #4: an archetype component view defines a fixed subset of components that may be
/// shared across multiple archetypes. The world template must emit per-view struct and
/// accessor pairs so that a single archetype match can return all requested components by
/// index instead of relying on N separate entity-location lookups.
#[test]
fn view_emits_structs_and_accessors() {
    const YAML: &str = r#"
components:
  - name: Position
  - name: Velocity
  - name: Sprite
archetypes:
  - name: Particle
    components: [Position, Velocity]
  - name: Decoration
    components: [Position, Sprite]
views:
  - name: Movable
    components: [Position, Velocity]
worlds:
  - name: Main
    archetypes: [Particle, Decoration]
phases:
  - name: Update
systems:
  - name: Move
    phase: Update
    inputs: [Velocity]
    outputs: [Position]
"#;

    let code = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("Failed to build ECS");

    assert!(
        code.world.contains("pub struct MovableView<'archetype>"),
        "MovableView struct missing from generated world output"
    );
    assert!(
        code.world.contains("pub struct MovableViewMut<'archetype>"),
        "MovableViewMut struct missing from generated world output"
    );
    assert!(
        code.world.contains("pub trait ViewAccess"),
        "ViewAccess trait missing from generated world output"
    );
    assert!(
        code.world.contains("pub trait ViewAccessMut: ViewAccess"),
        "ViewAccessMut trait missing from generated world output"
    );
    assert!(
        code.world.contains("fn get_movable_view("),
        "get_movable_view accessor missing from generated world output"
    );
    assert!(
        code.world.contains("fn get_movable_view_mut("),
        "get_movable_view_mut accessor missing from generated world output"
    );
    // Only Particle (Position + Velocity) satisfies the Movable view; Decoration must be excluded.
    let body_start = code
        .world
        .find("fn get_movable_view(")
        .expect("get_movable_view emitted");
    let body = &code.world[body_start..body_start.saturating_add(2000)];
    assert!(
        body.contains("ParticleArchetype::ID"),
        "Movable view must dispatch on the Particle archetype"
    );
    assert!(
        !body.contains("DecorationArchetype::ID"),
        "Movable view must not dispatch on the Decoration archetype (missing Velocity)"
    );
}

/// A view referencing an undefined component must be rejected at validation time so users get a
/// clear error instead of a cryptic codegen failure later.
#[test]
fn view_with_unknown_component_is_rejected() {
    const YAML: &str = r#"
components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
views:
  - name: Bogus
    components: [Velocity]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
systems:
  - name: Tick
    phase: Update
    outputs: [Position]
"#;

    let err = match EcsCode::generate(BufReader::new(YAML.as_bytes())) {
        Ok(_) => panic!("view referencing undefined component must fail"),
        Err(e) => e,
    };
    match err {
        EcsError::MissingComponentInView(component, view) => {
            assert_eq!(component, "VelocityComponent");
            assert_eq!(view, "Bogus");
        }
        other => panic!("expected MissingComponentInView, got {other:?}"),
    }
}

/// A view whose component set is not satisfied by any archetype is a configuration mistake; the
/// resulting accessor would only ever return `None`. Reject it at build time instead.
#[test]
fn view_without_matching_archetype_is_rejected() {
    const YAML: &str = r#"
components:
  - name: Position
  - name: Velocity
archetypes:
  - name: Static
    components: [Position]
views:
  - name: Movable
    components: [Position, Velocity]
worlds:
  - name: Main
    archetypes: [Static]
phases:
  - name: Update
systems:
  - name: Tick
    phase: Update
    outputs: [Position]
"#;

    let err = match EcsCode::generate(BufReader::new(YAML.as_bytes())) {
        Ok(_) => panic!("view with no matching archetype must fail"),
        Err(e) => e,
    };
    match err {
        EcsError::NoMatchingArchetypeForView(name) => assert_eq!(name, "Movable"),
        other => panic!("expected NoMatchingArchetypeForView, got {other:?}"),
    }
}

/// Views that match archetypes outside the world's own archetype list must be filtered out per
/// world; otherwise the generated `ViewAccess` impl on `<W>Archetypes` would try to dispatch on
/// archetype IDs the world does not own.
#[test]
fn view_accessor_only_emits_for_world_archetypes() {
    const YAML: &str = r#"
components:
  - name: Position
  - name: Velocity
archetypes:
  - name: Particle
    components: [Position, Velocity]
  - name: Static
    components: [Position]
views:
  - name: Movable
    components: [Position, Velocity]
worlds:
  - name: Main
    archetypes: [Static]
phases:
  - name: Update
systems:
  - name: Tick
    phase: Update
    outputs: [Position]
"#;

    let code = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("Failed to build ECS");

    // Top-level view struct still emits because Movable matches Particle at the ECS level.
    assert!(
        code.world.contains("pub struct MovableView<'archetype>"),
        "MovableView struct must still emit at the ECS level"
    );
    // The MainWorld owns only Static, which does not satisfy Movable; no per-world accessor impl
    // should be emitted. The trait itself still carries default `fn get_movable_view(...)` methods,
    // so check specifically for the impl block on the world's archetype storage.
    assert!(
        !code
            .world
            .contains("impl ViewAccess for MainWorldArchetypes"),
        "MainWorld must not emit a ViewAccess impl because none of its archetypes satisfy any view"
    );
    assert!(
        !code
            .world
            .contains("impl ViewAccessMut for MainWorldArchetypes"),
        "MainWorld must not emit a ViewAccessMut impl because none of its archetypes satisfy any view"
    );
}

/// A multi-line YAML description on a view must not leak un-commented continuation lines into
/// generated Rust. The doc-comment line in the template emits a single `///` prefix; the
/// `doc_lines` filter has to re-prefix every embedded newline so the output stays syntactically
/// valid as a doc comment block.
#[test]
fn view_description_multiline_renders_as_doc_lines() {
    const YAML: &str = "
components:
  - name: Position
  - name: Velocity
archetypes:
  - name: Particle
    components: [Position, Velocity]
views:
  - name: Movable
    description: |
      First line of the description.
      Second line that would otherwise break the doc comment.
    components: [Position, Velocity]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
systems:
  - name: Tick
    phase: Update
    outputs: [Position]
";

    let code = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("Failed to build ECS");

    let struct_start = code
        .world
        .find("pub struct MovableView<'archetype>")
        .expect("MovableView struct missing");
    let preceding = &code.world[..struct_start];
    let doc_block_start = preceding
        .rfind("/// A read-only view of an entity")
        .expect("MovableView doc block missing");
    let doc_block = &preceding[doc_block_start..];

    assert!(
        doc_block.contains("/// First line of the description."),
        "first description line should be emitted with `///` prefix"
    );
    assert!(
        doc_block.contains("/// Second line that would otherwise break the doc comment."),
        "second description line must be re-prefixed with `///` instead of leaking as bare Rust"
    );

    for line in doc_block.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        assert!(
            trimmed.starts_with("///") || trimmed.starts_with("#[") || trimmed.starts_with("pub "),
            "doc block above MovableView contains non-comment line: {line:?}"
        );
    }
}

/// The scheduler's name-based tie-break is only total if system names are unique. Two systems
/// declared with the same name in YAML must therefore be rejected at validation time, not
/// silently collapsed by the internal `name -> phase` HashMap.
#[test]
fn duplicate_system_name_is_rejected() {
    const YAML: &str = r#"
components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
systems:
  - name: Tick
    phase: Update
    outputs: [Position]
  - name: Tick
    phase: Update
    inputs: [Position]
"#;

    let reader = BufReader::new(YAML.as_bytes());
    let err = match EcsCode::generate(reader) {
        Ok(_) => panic!("duplicate system name must fail"),
        Err(e) => e,
    };
    match err {
        EcsError::DuplicateSystem(name) => assert_eq!(name, "Tick"),
        other => panic!("expected DuplicateSystem, got {other:?}"),
    }
}

/// Issue #98: a phase declared twice must be rejected at validation time instead of
/// surfacing later as a compile error in the generated code.
#[test]
fn duplicate_phase_name_is_rejected() {
    const YAML: &str = r#"
components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
  - name: Update
systems:
  - name: Tick
    phase: Update
    outputs: [Position]
"#;

    let Err(err) = EcsCode::generate(BufReader::new(YAML.as_bytes())) else {
        panic!("duplicate phase name must fail");
    };

    match err {
        EcsError::DuplicatePhase(name) => assert_eq!(name, "Update"),
        other => panic!("expected DuplicatePhase, got {other:?}"),
    }
}

/// Issue #98: a world declared twice must be rejected at validation time instead of
/// surfacing later as a compile error in the generated code.
#[test]
fn duplicate_world_name_is_rejected() {
    const YAML: &str = r#"
components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle]
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
systems:
  - name: Tick
    phase: Update
    outputs: [Position]
"#;

    let Err(err) = EcsCode::generate(BufReader::new(YAML.as_bytes())) else {
        panic!("duplicate world name must fail");
    };

    match err {
        EcsError::DuplicateWorld(name) => assert_eq!(name, "Main"),
        other => panic!("expected DuplicateWorld, got {other:?}"),
    }
}

/// The `CreateSystem<..>` bounds of `new_with_events` must be joined with `+` once a world
/// has more than one system; otherwise the generated world does not parse.
#[test]
fn create_system_bounds_are_joined() {
    let file = include_str!("ecs.yaml");
    let reader = BufReader::new(file.as_bytes());
    let code = EcsCode::generate(reader).expect("Failed to build ECS");
    assert!(code.world.contains("+ CreateSystem<"));
    assert!(!code.world.contains(">CreateSystem<"));
}

/// `par_apply_system_phase_*` used to check the number of *groups* to decide whether a phase has
/// a single system, so a phase whose systems all fit into one parallel group ran them
/// sequentially. Only a phase with exactly one system may skip spawning.
#[test]
fn single_group_with_several_systems_runs_in_parallel() {
    const YAML: &str = r#"
components:
  - name: Position
  - name: Velocity
archetypes:
  - name: Particle
    components: [Position, Velocity]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
systems:
  - name: Move
    phase: Update
    outputs: [Position]
  - name: Push
    phase: Update
    outputs: [Velocity]
"#;

    let code = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("Failed to build ECS");

    let start = code
        .world
        .find("fn par_apply_system_phase_update(")
        .expect("par_apply_system_phase_update missing");
    let body = &code.world[start..];
    let end = body[1..].find("\n    fn ").map_or(body.len(), |i| i + 1);
    let body = &body[..end];
    assert!(
        body.contains("rayon::scope"),
        "two independent systems in one group must be spawned in parallel"
    );
    assert!(!body.contains("Only one system in this phase"));
}

/// A `lookup` system is handed the world's entire archetype storage, so it must not share a
/// parallel group with a system writing any component, even one it never looks up.
#[test]
fn lookup_system_does_not_share_a_group_with_writers() {
    const YAML: &str = r#"
components:
  - name: Position
  - name: Sprite
archetypes:
  - name: Particle
    components: [Position]
  - name: Decoration
    components: [Position, Sprite]
worlds:
  - name: Main
    archetypes: [Particle, Decoration]
phases:
  - name: Update
systems:
  - name: Follow
    phase: Update
    inputs: [Position]
    lookup: [Position]
    preflight: true
  - name: Spin
    phase: Update
    outputs: [Sprite]
"#;

    let code = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("Failed to build ECS");
    assert!(
        code.world.contains("// System group 2"),
        "Follow and Spin must be scheduled into separate groups"
    );
}

/// Regression for issue #60: unknown keys used to be dropped silently, so an outdated state use
/// such as `write: true` (pre-0.0.7 spelling of `default: write`) generated read-only access and
/// only surfaced as a trait signature mismatch in user code. Deserialization must now reject it
/// and name the offending key.
#[test]
fn unknown_keys_are_rejected() {
    const YAML: &str = r#"
states:
  - name: Race
components:
  - name: Position
archetypes:
  - name: Car
    components: [Position]
worlds:
  - name: Main
    archetypes: [Car]
phases:
  - name: Update
systems:
  - name: Driving
    phase: Update
    outputs: [Position]
    states:
      - use: Race
        write: true
"#;

    let Err(error) = EcsCode::generate(BufReader::new(YAML.as_bytes())) else {
        panic!("unknown key `write` must be rejected");
    };
    assert!(
        matches!(error, EcsError::InvalidDefinition(_)),
        "expected InvalidDefinition, got {error:?}"
    );
    assert!(
        error.to_string().contains("unknown field `write`"),
        "error should name the unknown key: {error}"
    );
}

/// Issue #64: `stateless: true` systems get a generated unit data struct and a blanket
/// `CreateSystem` impl; stateful systems keep both on the user side.
#[test]
fn stateless_systems_generate_data_and_factory_impl() {
    const YAML: &str = r#"
components:
  - name: Position
archetypes:
  - name: Car
    components: [Position]
worlds:
  - name: Main
    archetypes: [Car]
phases:
  - name: Update
systems:
  - name: Driving
    phase: Update
    stateless: true
    outputs: [Position]
  - name: Steering
    phase: Update
    outputs: [Position]
"#;

    let code = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("Failed to build ECS");
    assert!(code.systems.contains("pub struct DrivingSystemData;"));
    assert!(
        code.systems
            .contains("impl<F: ?Sized> CreateSystem<DrivingSystem> for F")
    );
    assert!(!code.systems.contains("pub struct SteeringSystemData"));
    assert!(!code.systems.contains("CreateSystem<SteeringSystem> for F"));
}

/// Issue #80: `fallible: false` systems have no `Error` type and their hooks return `()`;
/// systems stay fallible by default.
#[test]
fn infallible_systems_have_no_error_type() {
    const YAML: &str = r#"
components:
  - name: Position
archetypes:
  - name: Car
    components: [Position]
worlds:
  - name: Main
    archetypes: [Car]
phases:
  - name: Update
systems:
  - name: Driving
    phase: Update
    fallible: false
    outputs: [Position]
  - name: Steering
    phase: Update
    outputs: [Position]
"#;

    let code = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("Failed to build ECS");
    let driving = trait_body(&code.systems, "pub trait ApplyDrivingSystem");
    assert!(!driving.contains("type Error"));
    assert!(!driving.contains("Result<"));
    let steering = trait_body(&code.systems, "pub trait ApplySteeringSystem");
    assert!(steering.contains("type Error: core::error::Error;"));
    assert!(steering.contains("-> Result<(), Self::Error>"));
}

/// Returns the generated code from `start` up to the next top-level item.
fn trait_body<'a>(code: &'a str, start: &str) -> &'a str {
    let begin = code.find(start).expect("trait not generated");
    let rest = &code[begin..];
    let end = rest.find("\n}\n").expect("trait not closed");
    &rest[..end]
}

/// `ecs_gen.rs` (for `sillyecs::include_ecs!`) holds all generated code. It glob-imports the
/// include site's parent only while some user types are referred to by their bare names.
#[test]
fn module_file_imports_parent_only_for_bare_names() {
    const YAML: &str = r#"
components:
  - name: Position
archetypes:
  - name: Car
    components: [Position]
worlds:
  - name: Main
    archetypes: [Car]
phases:
  - name: Update
systems:
  - name: Driving
    phase: Update
    outputs: [Position]
"#;

    let bare = EcsCode::generate(BufReader::new(YAML.as_bytes())).expect("Failed to build ECS");
    assert!(bare.module.contains("use super::*;"));
    for part in [
        &bare.components,
        &bare.archetypes,
        &bare.systems,
        &bare.world,
    ] {
        assert!(bare.module.contains(part.as_str()));
    }

    let with_paths = format!(
        "{YAML}paths:\n  components: crate::game\n  states: crate::game\n  systems: crate::game\n"
    );
    let qualified =
        EcsCode::generate(BufReader::new(with_paths.as_bytes())).expect("Failed to build ECS");
    assert!(!qualified.module.contains("use super::*;"));
}

/// Issue #79: each fixed-time phase gets an interpolation accessor, other phases do not.
#[test]
fn fixed_phase_emits_alpha_accessor() {
    let file = include_str!("ecs.yaml");
    let reader = BufReader::new(file.as_bytes());
    let code = EcsCode::generate(reader).expect("Failed to build ECS");

    assert!(
        code.world
            .contains("pub fn fixed_update_alpha(&self) -> f32")
    );
    assert!(!code.world.contains("pub fn update_alpha("));
}

/// A world runs only the phases its systems run in, plus the phases no world runs a system in
/// (issue #104). With one world, every phase stays, even one whose only system has no archetype
/// in the world.
#[test]
fn worlds_run_only_their_phases() {
    const WORLDS: &str = r"
worlds:
  - name: Main
    archetypes: [Particle, Decoration]
  - name: Sim
    archetypes: [Particle]
";
    const REST: &str = r"
components:
  - name: Position
  - name: Sprite
archetypes:
  - name: Particle
    components: [Position]
  - name: Decoration
    components: [Position, Sprite]
phases:
  - name: Update
  - name: Render
  - name: Idle
systems:
  - name: Move
    phase: Update
    outputs: [Position]
  - name: Draw
    phase: Render
    inputs: [Sprite]
";
    let generate = |worlds: &str| {
        EcsCode::generate(BufReader::new(format!("{worlds}{REST}").as_bytes()))
            .expect("Failed to build ECS")
            .world
    };

    let world = generate(WORLDS);
    let sim = &world[world
        .find("pub struct SimWorld<")
        .expect("SimWorld missing")..];
    assert!(sim.contains("fn apply_system_phase_update("));
    assert!(sim.contains("fn apply_system_phase_idle("));
    assert!(!sim.contains("fn apply_system_phase_render("));
    assert!(
        sim.contains(
            "struct SimWorldArchetypeCollection {\n    pub particle: ParticleArchetype,\n}"
        )
    );

    let single = generate("worlds:\n  - name: Main\n    archetypes: [Particle]\n");
    assert!(single.contains("fn apply_system_phase_render("));
}

/// Generates the world code for a world with two systems in a manual, an on-request and a
/// fixed phase, with the given `parallel` line.
fn world_with_parallel(parallel: &str) -> String {
    let yaml = format!(
        r#"
components:
  - name: Position
  - name: Velocity
archetypes:
  - name: Particle
    components: [Position, Velocity]
worlds:
  - name: Main
    {parallel}
    archetypes: [Particle]
phases:
  - name: Render
    manual: true
  - name: Update
    on_request: true
  - name: Physics
    fixed: 60Hz
systems:
  - name: Move
    phase: Update
    outputs: [Position]
  - name: Push
    phase: Update
    outputs: [Velocity]
  - name: Draw
    phase: Render
    inputs: [Position]
  - name: Step
    phase: Physics
    outputs: [Velocity]
"#
    );

    EcsCode::generate(BufReader::new(yaml.as_bytes()))
        .expect("Failed to build ECS")
        .world
}

/// A world gets the Rayon phase runners by default and with `parallel: true`.
#[test]
fn parallel_runners_are_generated_by_default() {
    for code in [
        world_with_parallel(""),
        world_with_parallel("parallel: true"),
    ] {
        assert!(code.contains("pub fn par_apply_system_phases("));
        assert!(code.contains("pub fn par_apply_system_phase_render("));
        assert!(code.contains("fn par_apply_system_phase_update("));
        assert!(code.contains("fn par_apply_system_phase_physics("));
        assert!(code.contains("rayon::scope"));
    }
}

/// `parallel: false` leaves out the Rayon phase runners and every doc link to them (issue
/// #118). The sequential runners stay.
#[test]
fn parallel_false_omits_the_parallel_runners() {
    let code = world_with_parallel("parallel: false");

    assert!(!code.contains("fn par_apply_"), "parallel runner generated");
    assert!(!code.contains("rayon::"), "Rayon still used");
    assert!(
        !code.contains("Self::par_apply"),
        "doc link to a missing runner"
    );
    assert!(!code.contains("self.par_apply"), "call of a missing runner");
    assert!(code.contains("pub fn apply_system_phases("));
    assert!(code.contains("pub fn apply_system_phase_render("));
    assert!(code.contains("fn apply_system_phase_update("));
    assert!(code.contains("fn apply_system_phase_physics("));
}
