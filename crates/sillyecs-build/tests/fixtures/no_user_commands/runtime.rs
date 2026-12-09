// Runtime tests for the `no_user_commands` fixture; see `full_coverage/runtime.rs`.

use super::*;

/// "No user commands" is not "no commands": queued spawns and despawns still reach the world.
#[test]
fn queued_spawn_and_despawn_reach_the_world() {
    let mut world = World::new(&(), Queue::default());
    let spawn = || {
        WorldCommand::SpawnEntity(ArchetypeEntityData::Particle(ParticleEntityData {
            position: PositionData::default(),
        }))
    };

    world.command(spawn()).expect("queue spawn");
    world.command(spawn()).expect("queue spawn");
    assert!(world.is_empty(), "commands are deferred");

    world.apply_system_phases();
    assert_eq!(world.len(), 2, "the queued spawns are applied");

    let id = world.spawn_particle_with(PositionComponent::from(PositionData::default()));
    world
        .command(WorldCommand::DespawnEntity(id))
        .expect("queue despawn");
    world.apply_system_phases();
    assert_eq!(world.len(), 2, "the queued despawn is applied");
    assert!(world.get_particle_entity(id).is_none());
}
