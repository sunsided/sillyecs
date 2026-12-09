//! Generation and validation of singleton archetypes (issue #83).

use sillyecs_build::{EcsCode, EcsError};
use std::io::BufReader;

/// Generates the ECS for a `Particle` archetype and a singleton `Player`, with `Traffic` reading
/// the player and the given `promotions` on `Particle`. `Draw` keeps the phase from having a
/// single system, which would make the parallel runner fall back to the sequential one.
fn generate(promotions: &str) -> Result<EcsCode, EcsError> {
    let yaml = format!(
        r"
components:
  - name: Position
  - name: Speed
  - name: Driver
archetypes:
  - name: Particle
    components: [Position, Speed]
    promotions: [{promotions}]
  - name: Player
    components: [Position, Driver]
    singleton: true
worlds:
  - name: Main
    archetypes: [Particle, Player]
phases:
  - name: Update
systems:
  - name: Traffic
    phase: Update
    outputs: [Speed]
    reads:
      - archetype: Player
        components: [Position, Driver]
  - name: Draw
    phase: Update
    inputs: [Driver]
"
    );
    EcsCode::generate(BufReader::new(yaml.as_bytes()))
}

/// The hooks get the singleton's one row as an `Option` of references, and both runners build
/// it from the read columns only.
#[test]
fn singleton_reads_are_an_option_of_references() {
    let code = generate("").expect("Failed to build ECS");

    assert!(code.systems.contains("pub driver: &'a DriverComponent,"));
    assert!(
        code.systems
            .contains("player_reads: Option<TrafficPlayerReads<'_>>,")
    );
    assert_eq!(
        code.world
            .matches("let player_reads = self.archetypes.collection.player.positions.first()")
            .count(),
        2,
        "the sequential and the parallel runner build the reads"
    );
}

/// Only the singleton's spawns return `Result`, it gets an accessor, and it has no `Spawn` impl,
/// whose signature cannot report the error.
#[test]
fn singleton_spawns_are_fallible() {
    let code = generate("").expect("Failed to build ECS");

    assert_eq!(
        code.world
            .matches("-> Result<::sillyecs::EntityId, ::sillyecs::SingletonExists>")
            .count(),
        2,
        "spawn_player and spawn_player_with"
    );
    assert!(
        code.world
            .contains("pub fn player(&self) -> Option<PlayerEntityRef<'_>>")
    );
    assert!(!code.world.contains("pub fn particle(&self)"));
    assert!(!code.world.contains("Spawn<PlayerEntityData>"));
    assert!(code.world.contains("Spawn<ParticleEntityData>"));
}

/// A promotion moves every entity of its source, so it must not target a singleton.
#[test]
fn promotion_to_a_singleton_is_rejected() {
    let Err(error) = generate("Player") else {
        panic!("generation must fail");
    };
    assert!(
        matches!(&error, EcsError::PromotionToSingleton(source, target)
            if source == "ParticleArchetype" && target == "PlayerArchetype"),
        "{error}"
    );
}
