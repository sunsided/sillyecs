//! Tests for the NOVA configuration (`EcsCode::generate_nova`, feature `nova`).
#![cfg(feature = "nova")]

use sillyecs_build::{ECS_SCHEMA, EcsCode, EcsError};
use std::io::BufReader;

/// Generates the code from a YAML configuration.
fn from_yaml(text: &str) -> Result<EcsCode, EcsError> {
    EcsCode::generate(BufReader::new(text.as_bytes()))
}

/// Generates the code from a NOVA configuration.
fn from_nova(text: &str) -> Result<EcsCode, EcsError> {
    EcsCode::generate_nova(BufReader::new(text.as_bytes()))
}

/// A minimal configuration with one phase, whose `fixed` setting is `{fixed}`.
fn with_fixed_phase(fixed: &str) -> String {
    format!(
        "components:\n  - name: Position\n\
         archetypes:\n  - name: Particle\n    components: [Position]\n\
         worlds:\n  - name: Main\n    archetypes: [Particle]\n\
         phases:\n  - name: Update\n    fixed: {fixed}\n\
         systems:\n  - name: Move\n    phase: Update\n    outputs: [Position]\n"
    )
}

/// The bundled schema is valid NOVA schema text.
#[test]
fn schema_parses() {
    novafile_schema::parse_schema(ECS_SCHEMA).expect("the bundled schema is valid");
}

/// Asserts that a YAML configuration and its NOVA twin are valid and generate the same code.
fn assert_same_code(yaml: &str, nova: &str) {
    let yaml = from_yaml(yaml).expect("the YAML configuration is valid");
    let nova = from_nova(nova).expect("the NOVA configuration is valid");

    assert_eq!(nova.components, yaml.components);
    assert_eq!(nova.archetypes, yaml.archetypes);
    assert_eq!(nova.systems, yaml.systems);
    assert_eq!(nova.world, yaml.world);
    assert_eq!(nova.module, yaml.module);
}

/// `tests/ecs.nova` is `tests/ecs.yaml` converted with `nvf convert`.
#[test]
fn nova_generates_the_same_code_as_yaml() {
    assert_same_code(include_str!("ecs.yaml"), include_str!("ecs.nova"));
}

/// The `full_coverage` compile fixture uses every configuration key but `user_commands`, so
/// its NOVA twin fails here when the model gains a key the schema lacks.
#[test]
fn full_coverage_fixture_reads_as_nova() {
    assert_same_code(
        include_str!("fixtures/full_coverage/ecs.yaml"),
        include_str!("fixtures/full_coverage/ecs.nova"),
    );
}

/// The `no_user_commands` compile fixture covers `user_commands`, which `full_coverage` lacks.
#[test]
fn no_user_commands_fixture_reads_as_nova() {
    assert_same_code(
        include_str!("fixtures/no_user_commands/ecs.yaml"),
        include_str!("fixtures/no_user_commands/ecs.nova"),
    );
}

/// NOVA types `true` as a boolean, YAML gives its text. Both mean a fixed phase.
#[test]
fn fixed_true_reads_in_both_formats() {
    let yaml = from_yaml(&with_fixed_phase("true")).expect("`fixed: true` is valid YAML config");
    let nova = from_nova(&with_fixed_phase("true")).expect("`fixed: true` is valid NOVA config");

    assert_eq!(nova.module, yaml.module);
}

/// The schema records are closed, as the model structs use `deny_unknown_fields`.
#[test]
fn schema_rejects_unknown_fields() {
    let text = with_fixed_phase("60 Hz") + "bogus: 1\n";
    let Err(error) = from_nova(&text) else {
        panic!("the schema has no `bogus` field");
    };

    assert!(
        matches!(error, EcsError::InvalidNovaDefinition(_)),
        "{error}"
    );
    assert!(error.to_string().contains("bogus"), "{error}");
}

/// `nvf convert` marks converted YAML with `@compat yaml`. Such a file reads as is.
#[test]
fn converted_yaml_reads() {
    let text = format!("@compat yaml\n{}", with_fixed_phase("60 Hz"));
    from_nova(&text).expect("`@compat yaml` is accepted");
}

/// Explicit nulls on optional fields read as absent, as in YAML.
#[test]
fn null_optional_fields_read() {
    let text = with_fixed_phase("60 Hz").replace(
        "  - name: Position\n",
        "  - name: Position\n    description: null\n",
    );
    from_nova(&text).expect("a null description is valid");
}

/// The schema checks the access levels against the `Access` enum.
#[test]
fn schema_rejects_unknown_access_levels() {
    let text = with_fixed_phase("60 Hz").replace(
        "    outputs: [Position]\n",
        "    outputs: [Position]\n    states:\n      - use: Input\n        system: execute\n",
    );
    let Err(error) = from_nova(&text) else {
        panic!("`execute` is no access level");
    };

    assert!(error.to_string().contains("execute"), "{error}");
}
