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

#[test]
fn schema_parses() {
    novafile_schema::parse_schema(ECS_SCHEMA).expect("the bundled schema is valid");
}

/// `tests/ecs.nova` is `tests/ecs.yaml` converted with `nvf convert`.
#[test]
fn nova_generates_the_same_code_as_yaml() {
    let yaml = from_yaml(include_str!("ecs.yaml")).expect("the YAML configuration is valid");
    let nova = from_nova(include_str!("ecs.nova")).expect("the NOVA configuration is valid");

    assert_eq!(nova.components, yaml.components);
    assert_eq!(nova.archetypes, yaml.archetypes);
    assert_eq!(nova.systems, yaml.systems);
    assert_eq!(nova.world, yaml.world);
    assert_eq!(nova.module, yaml.module);
}

/// NOVA types `true` as a boolean, YAML gives its text. Both mean a fixed phase.
#[test]
fn fixed_true_reads_in_both_formats() {
    let yaml = from_yaml(&with_fixed_phase("true")).expect("`fixed: true` is valid YAML config");
    let nova = from_nova(&with_fixed_phase("true")).expect("`fixed: true` is valid NOVA config");

    assert_eq!(nova.module, yaml.module);
}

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
