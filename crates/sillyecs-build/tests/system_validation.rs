//! Validation of system definitions that must fail with an [`EcsError`] instead of panicking.

use sillyecs_build::{EcsCode, EcsError};
use std::io::BufReader;

/// Regression for issue #106: a system with no `inputs`, `outputs` or `entities: true` used to
/// trip a `debug_assert` in code generation. It must be rejected with an error naming the system.
#[test]
fn system_without_components_is_rejected() {
    const YAML: &str = r"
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
  - name: Idle
    phase: Update
";

    let Err(err) = EcsCode::generate(BufReader::new(YAML.as_bytes())) else {
        panic!("a system without components must fail");
    };

    match err {
        EcsError::SystemWithoutComponents(name) => assert_eq!(name, "IdleSystem"),
        other => panic!("expected SystemWithoutComponents, got {other:?}"),
    }
}

/// `Position` and `PositionComponent` both generate the type `PositionComponent`. The duplicate
/// check used to compare the names as written, so the clash only surfaced as a compile error.
#[test]
fn components_with_the_same_generated_type_are_rejected() {
    const YAML: &str = r"
components:
  - name: Position
  - name: PositionComponent
archetypes:
  - name: Particle
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Update
systems:
  - name: Move
    phase: Update
    outputs: [Position]
";

    let Err(err) = EcsCode::generate(BufReader::new(YAML.as_bytes())) else {
        panic!("components with the same generated type must fail");
    };

    match err {
        EcsError::DuplicateComponentDefinition(name) => assert_eq!(name, "PositionComponent"),
        other => panic!("expected DuplicateComponentDefinition, got {other:?}"),
    }
}
