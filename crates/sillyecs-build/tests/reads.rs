//! Validation of cross-archetype `reads` entries on systems (issue #82).

use sillyecs_build::{EcsCode, EcsError};
use std::io::BufReader;

/// Everything but the `reads` system: `Particle` holds `Position` and `Speed`, `Player` holds
/// `Position`, `Speed` and `Driver`.
const PREFIX: &str = r"
components:
  - name: Position
  - name: Speed
  - name: Driver
archetypes:
  - name: Particle
    components: [Position, Speed]
  - name: Player
    components: [Position, Speed, Driver]
worlds:
  - name: Main
    archetypes: [Particle, Player]
phases:
  - name: Update
systems:
";

/// Generates the ECS for [`PREFIX`] plus the given `systems` entries.
fn generate(systems: &str) -> Result<EcsCode, EcsError> {
    let yaml = format!("{PREFIX}{systems}");
    EcsCode::generate(BufReader::new(yaml.as_bytes()))
}

/// Generates the ECS for [`PREFIX`] plus the given `systems` entries and returns the error.
///
/// # Panics
///
/// Panics if generation succeeds.
fn generate_err(systems: &str) -> EcsError {
    match generate(systems) {
        Ok(_) => panic!("generation must fail"),
        Err(error) => error,
    }
}

/// The hooks take one `<System><Archetype>Reads` struct per entry, and both runners build it
/// from the read archetype's columns. `Draw` keeps the phase from having a single system, which
/// would make the parallel runner fall back to the sequential one.
#[test]
fn reads_are_passed_to_the_hooks() {
    let code = generate(
        r"
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Player
        components: [Position, Driver]
  - name: Draw
    phase: Update
    inputs: [Driver]
",
    )
    .expect("Failed to build ECS");

    assert!(code.systems.contains("pub struct TrafficPlayerReads<'a>"));
    assert!(code.systems.contains("pub drivers: &'a [DriverComponent],"));
    assert!(
        code.systems
            .contains("player_reads: TrafficPlayerReads<'_>,")
    );
    assert_eq!(
        code.world
            .matches("let player_reads = TrafficPlayerReads {")
            .count(),
        2,
        "the sequential and the parallel runner build the reads"
    );
}

/// Writing a component in one archetype while reading it from another is fine: the columns are
/// distinct.
#[test]
fn reading_an_output_of_an_archetype_that_is_not_iterated_is_allowed() {
    generate(
        r"
  - name: Traffic
    phase: Update
    inputs: [Driver]
    outputs: [Speed]
    reads:
      - archetype: Particle
        components: [Speed]
",
    )
    .expect("Failed to build ECS");
}

/// An entry naming an undefined archetype is rejected.
#[test]
fn unknown_archetype_is_rejected() {
    let error = generate_err(
        r"
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Ghost
        components: [Position]
",
    );
    assert!(
        matches!(&error, EcsError::MissingArchetypeInSystemReads { system, archetype }
            if system == "Traffic" && archetype == "Ghost"),
        "{error:?}"
    );
}

/// An entry naming a component the archetype does not hold is rejected.
#[test]
fn component_outside_the_archetype_is_rejected() {
    let error = generate_err(
        r"
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Particle
        components: [Driver]
",
    );
    assert!(
        matches!(&error, EcsError::MissingComponentInSystemReads { archetype, component, .. }
            if archetype == "Particle" && component == "Driver"),
        "{error:?}"
    );
}

/// Two entries for the same archetype are rejected.
#[test]
fn duplicate_archetype_is_rejected() {
    let error = generate_err(
        r"
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Player
        components: [Position]
      - archetype: Player
        components: [Driver]
",
    );
    assert!(
        matches!(&error, EcsError::DuplicateArchetypeInSystemReads { archetype, .. }
            if archetype == "Player"),
        "{error:?}"
    );
}

/// A component listed twice in one entry is rejected.
#[test]
fn duplicate_component_is_rejected() {
    let error = generate_err(
        r"
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Player
        components: [Position, Position]
",
    );
    assert!(
        matches!(&error, EcsError::DuplicateComponentInSystemReads { component, .. }
            if component == "Position"),
        "{error:?}"
    );
}

/// An entry without components would generate a struct with an unused lifetime.
#[test]
fn entry_without_components_is_rejected() {
    let error = generate_err(
        r"
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Player
        components: []
",
    );
    assert!(
        matches!(&error, EcsError::SystemReadsWithoutComponents { archetype, .. }
            if archetype == "Player"),
        "{error:?}"
    );
}

/// `Traffic` iterates `Player` (it has `Speed`) and writes its `Speed` column, so reading that
/// column would borrow it shared and mutably at once.
#[test]
fn reading_an_output_of_an_iterated_archetype_is_rejected() {
    let error = generate_err(
        r"
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Player
        components: [Driver, Speed]
",
    );
    assert!(
        matches!(&error, EcsError::AliasingSystemRead { system, archetype, component }
            if system == "Traffic" && archetype == "Player" && component == "Speed"),
        "{error:?}"
    );
}

/// A component reached only through `reads` lists the reading system in its generated docs,
/// like one in the system's `inputs` or `outputs`.
#[test]
fn reads_count_as_component_use_in_the_docs() {
    let code = generate(
        r"
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Player
        components: [Driver]
",
    )
    .expect("valid reads");

    // The `ComponentId::Driver` variant's docs, which list the systems using `Driver`.
    let start = code
        .components
        .find("/// The [`Driver`](DriverComponent) component.")
        .expect("Driver variant docs");
    let end = start
        + code.components[start..]
            .find("Driver = ")
            .expect("Driver variant");
    assert!(
        code.components[start..end].contains("- [`TrafficSystem`] ([`SystemId::Traffic`])"),
        "Driver must list Traffic as a system using it"
    );
}
