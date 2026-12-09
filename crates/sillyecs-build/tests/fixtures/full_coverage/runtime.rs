// Runtime tests for the `full_coverage` fixture. Compiled as a `#[cfg(test)]`
// module of the synthetic library crate and run with `cargo test` by
// `tests/compile_generated.rs`, so they exercise the generated code's behavior,
// not just that it compiles.

use super::*;

fn world() -> MainWorld<NoOpPhaseEvents, CommandQueue> {
    MainWorld::new(&SystemFactory, MainWorldStates::default(), CommandQueue::new())
}

fn spawn_particle(world: &mut MainWorld<NoOpPhaseEvents, CommandQueue>) -> ::sillyecs::EntityId {
    world.spawn_particle_with(
        PositionComponent::from(PositionData::default()),
        VelocityComponent::from(VelocityData::default()),
    )
}

/// Regression: dropping the last entity of an archetype that still holds others indexed past
/// the end of the shrunk entity list and panicked.
#[test]
fn despawning_the_last_entity_keeps_the_others() {
    let mut world = world();
    let first = spawn_particle(&mut world);
    let last = spawn_particle(&mut world);

    world.despawn_by_id(last).expect("despawn last entity");
    assert_eq!(world.len(), 1);

    world.despawn_by_id(first).expect("despawn remaining entity");
    assert!(world.is_empty());
}

/// Despawning from the middle moves the last entity into the hole; its location must follow so
/// it can still be despawned by ID.
#[test]
fn despawning_moves_the_last_entity_into_the_hole() {
    let mut world = world();
    let first = spawn_particle(&mut world);
    let middle = spawn_particle(&mut world);
    let last = spawn_particle(&mut world);

    world.despawn_by_id(first).expect("despawn first entity");
    world.despawn_by_id(last).expect("despawn moved entity");
    world.despawn_by_id(middle).expect("despawn remaining entity");
    assert!(world.is_empty());
}

/// Commands travel through the runtime crate's queue, which only implements the runtime
/// `CommandSender`/`CommandReceiver`, and are applied on the next phase run.
#[test]
fn queued_commands_are_applied_by_the_next_phase_run() {
    let mut world = world();
    let id = spawn_particle(&mut world);

    world
        .command(WorldCommand::DespawnEntity(id))
        .expect("queue despawn");
    world
        .command(WorldCommand::User(UserCommand::Spawn))
        .expect("queue user command");
    assert_eq!(world.len(), 1, "commands are deferred");

    world.apply_system_phases();
    assert!(
        world.get_particle_entity(id).is_none(),
        "the despawn is applied"
    );
    assert_eq!(world.len(), 1, "the handler spawned a particle for the user command");
}

/// The fixed-step alpha is the accumulator remainder as a fraction of the step: zero on the
/// first frame (whose delta time is zero), and the elapsed time over the step afterwards.
#[test]
fn fixed_alpha_reports_the_step_remainder() {
    const SLEEP: std::time::Duration = std::time::Duration::from_millis(5);

    let mut world = world();
    let step = SystemPhase::FIXED_UPDATE_SECS;

    // Taken before the first frame starts, so the second frame's delta time fits inside it.
    let before = std::time::Instant::now();
    world.apply_system_phases();
    assert!(world.fixed_update_alpha().abs() < f32::EPSILON, "first frame has no delta time");

    std::thread::sleep(SLEEP);
    world.apply_system_phases();
    let elapsed = before.elapsed().as_secs_f32();

    let alpha = world.fixed_update_alpha();
    assert!((0.0..1.0).contains(&alpha), "alpha {alpha} out of range");

    // Only check the exact remainder when no full step ran, i.e. the machine was not stalled.
    if elapsed < step {
        let remainder = alpha * step;
        assert!(remainder >= SLEEP.as_secs_f32(), "remainder {remainder} below the sleep");
        assert!(remainder <= elapsed, "remainder {remainder} above the elapsed {elapsed}");
    }
}

/// `Steer` iterates `Particle` and `LivingParticle` and reads the `Decoration` and `Particle`
/// columns through `reads`; both runners must hand it the other archetype's data, including
/// while `Particle`'s `Velocity` column is borrowed mutably for the same call.
#[test]
fn reads_hand_the_other_archetypes_columns_to_apply_many() {
    for parallel in [false, true] {
        let mut world = world();
        let particle = spawn_particle(&mut world);
        let living = world.spawn_living_particle_with(
            PositionComponent::from(PositionData::default()),
            VelocityComponent::from(VelocityData::default()),
            HealthComponent::from(HealthData(1)),
        );
        world.spawn_decoration_with(
            PositionComponent::from(PositionData { x: 3.0, y: 0.0 }),
            SpriteComponent::from(SpriteData(0)),
            MeshComponent::from(MeshData([[0.5; 16]; 16])),
        );
        world.spawn_decoration_with(
            PositionComponent::from(PositionData { x: 4.0, y: 0.0 }),
            SpriteComponent::from(SpriteData(0)),
            MeshComponent::from(MeshData::default()),
        );

        world.request_update_phase();
        if parallel {
            world.par_apply_system_phases();
        } else {
            world.apply_system_phases();
        }

        // `Particle` is both iterated (`Velocity` written) and read (`Position`); `LivingParticle`
        // is only iterated. Both must see the same reads.
        let entity = world.get_particle_entity(particle).expect("particle exists");
        assert!((entity.velocity.x - 7.0).abs() < f32::EPSILON, "parallel: {parallel}");
        assert!((entity.velocity.y - 1.5).abs() < f32::EPSILON, "parallel: {parallel}");
        let entity = world.get_living_particle_entity(living).expect("living particle exists");
        assert!((entity.velocity.x - 7.0).abs() < f32::EPSILON, "parallel: {parallel}");
        assert!((entity.velocity.y - 1.5).abs() < f32::EPSILON, "parallel: {parallel}");
    }
}

/// Regression for issue #92: phase hooks overwrite the frame timing in the context, so a manual
/// phase run between two frames made the next frame's delta reach back to that phase's
/// previous start, here the world's creation. The fixed-step accumulator must only ever add the
/// time between two frame starts.
#[test]
fn fixed_accumulator_adds_only_the_frame_delta() {
    /// Runs a frame, sequentially or in parallel.
    type Frame = fn(&mut MainWorld<NoOpPhaseEvents, CommandQueue>);

    const FRAMES: [(Frame, Frame); 2] = [
        (MainWorld::apply_system_phases, MainWorld::apply_system_phase_render),
        (MainWorld::par_apply_system_phases, MainWorld::par_apply_system_phase_render),
    ];

    for (run_frame, run_render) in FRAMES {
        let mut world = world();

        // Older than the first frame; with the bug, it leaked into the second frame's delta.
        std::thread::sleep(std::time::Duration::from_millis(8));

        let before = std::time::Instant::now();
        run_frame(&mut world);
        run_render(&mut world);
        run_frame(&mut world);
        let elapsed = before.elapsed().as_secs_f32();

        // The remainder never exceeds the delta added, which fits between `before` and now.
        let remainder = world.fixed_update_alpha() * SystemPhase::FIXED_UPDATE_SECS;
        assert!(remainder <= elapsed, "remainder {remainder} above the elapsed {elapsed}");
    }
}

/// Regression for issue #93: a system that reports not-ready skips its phase hooks in both
/// runners. The parallel runner used a non-short-circuiting `&`, so it still ran
/// `on_begin_phase`, and it ran `on_end_phase` unconditionally.
#[test]
fn not_ready_system_skips_its_phase_hooks() {
    let runners: [(&str, fn(&mut MainWorld<NoOpPhaseEvents, CommandQueue>)); 2] = [
        ("sequential", MainWorld::apply_system_phases),
        ("parallel", MainWorld::par_apply_system_phases),
    ];

    for (name, run) in runners {
        let mut world = world();
        world.states.input.paused = true;
        world.request_update_phase();
        run(&mut world);

        assert_eq!(world.states.input.begin_phase_calls, 0, "{name}: on_begin_phase ran");
        assert_eq!(world.states.input.end_phase_calls, 0, "{name}: on_end_phase ran");

        // Control: once ready, the same run reaches both hooks, so the zeros above are not vacuous.
        world.states.input.paused = false;
        world.request_update_phase();
        run(&mut world);

        assert_eq!(world.states.input.begin_phase_calls, 1, "{name}: on_begin_phase skipped");
        assert_eq!(world.states.input.end_phase_calls, 1, "{name}: on_end_phase skipped");
    }
}

/// Spawns the singleton `Player` at the given `y` position.
fn spawn_player(
    world: &mut MainWorld<NoOpPhaseEvents, CommandQueue>,
    y: f32,
) -> Result<::sillyecs::EntityId, ::sillyecs::SingletonExists> {
    world.spawn_player_with(
        PositionComponent::from(PositionData { x: 0.0, y }),
        HealthComponent::from(HealthData(1)),
    )
}

/// The singleton `Player` holds at most one entity: a second spawn fails and names the first,
/// and after a despawn the slot is free again.
#[test]
fn singleton_spawns_at_most_one_entity() {
    let mut world = world();
    assert!(world.player().is_none(), "no player before the first spawn");

    let player = spawn_player(&mut world, 1.0).expect("first spawn");
    assert_eq!(world.player().expect("player exists").entity_id, player);

    let error = spawn_player(&mut world, 2.0).expect_err("second spawn");
    assert_eq!(error.existing, player);
    let error = world
        .spawn_player(PlayerEntityComponents {
            position: PositionComponent::from(PositionData::default()),
            health: HealthComponent::from(HealthData(1)),
        })
        .expect_err("second spawn through the components");
    assert_eq!(error.existing, player);
    assert_eq!(world.len(), 1, "the failed spawns added nothing");

    world.despawn_by_id(player).expect("despawn player");
    assert!(world.player().is_none(), "no player after the despawn");
    let respawned = spawn_player(&mut world, 3.0).expect("spawn after the despawn");
    assert_ne!(respawned, player);
}

/// A queued singleton spawn succeeds while the singleton is missing. Once it exists, a queued
/// spawn cannot return the error, so it is dropped.
#[test]
fn queued_singleton_spawn_is_dropped_while_it_exists() {
    /// Queues a `Player` spawn and runs a frame to apply it.
    fn queue_player(world: &mut MainWorld<NoOpPhaseEvents, CommandQueue>) {
        let data = PlayerEntityData {
            position: PositionData::default(),
            health: HealthData(1),
        };
        world
            .command(WorldCommand::SpawnEntity(ArchetypeEntityData::Player(data)))
            .expect("queue spawn");
        world.apply_system_phases();
    }

    let mut world = world();
    queue_player(&mut world);
    let player = world.player().expect("the queued spawn was applied").entity_id;

    queue_player(&mut world);
    assert_eq!(world.len(), 1, "the second queued spawn was dropped");
    assert_eq!(world.player().expect("player exists").entity_id, player);
}

/// `Steer` reads the singleton `Player` as an `Option`: `None` adds nothing to the velocity,
/// `Some` adds the player's `y`, in both runners. `Heal` writes the player's `Health` in the same
/// parallel group.
#[test]
fn singleton_reads_are_none_until_the_entity_exists() {
    let runners: [(&str, fn(&mut MainWorld<NoOpPhaseEvents, CommandQueue>)); 2] = [
        ("sequential", MainWorld::apply_system_phases),
        ("parallel", MainWorld::par_apply_system_phases),
    ];

    for (name, run) in runners {
        let mut world = world();
        let particle = spawn_particle(&mut world);

        world.request_update_phase();
        run(&mut world);
        let velocity = &world.get_particle_entity(particle).expect("particle").velocity;
        assert!((velocity.y - 1.0).abs() < f32::EPSILON, "{name}: without player");

        let player = spawn_player(&mut world, 2.0).expect("spawn player");
        world.request_update_phase();
        run(&mut world);
        let velocity = &world.get_particle_entity(particle).expect("particle").velocity;
        assert!((velocity.y - 3.0).abs() < f32::EPSILON, "{name}: with player");

        world.despawn_by_id(player).expect("despawn player");
        world.request_update_phase();
        run(&mut world);
        let velocity = &world.get_particle_entity(particle).expect("particle").velocity;
        assert!((velocity.y - 1.0).abs() < f32::EPSILON, "{name}: after the despawn");
    }
}

/// Two systems may queue a despawn of the same entity in one phase. The second despawn finds
/// no entity; a queued command cannot return the error, so it is logged and dropped.
#[test]
fn queued_despawn_of_a_missing_entity_is_dropped() {
    let mut world = world();
    let id = spawn_particle(&mut world);
    let other = spawn_particle(&mut world);

    for _ in 0..2 {
        world
            .command(WorldCommand::DespawnEntity(id))
            .expect("queue despawn");
    }

    world.apply_system_phases();
    assert!(world.get_particle_entity(id).is_none(), "the first despawn is applied");
    assert!(world.get_particle_entity(other).is_some(), "the other particle stays");
    assert_eq!(world.len(), 1);
}

/// `Sim` lacks `Player`. Worlds share systems, so a system can queue a spawn of an archetype
/// its world lacks; the command is logged and dropped.
#[test]
fn queued_spawn_of_an_archetype_the_world_lacks_is_dropped() {
    let mut sim: SimWorld<NoOpPhaseEvents, CommandQueue> =
        SimWorld::new(&SystemFactory, CommandQueue::new());
    let data = PlayerEntityData {
        position: PositionData::default(),
        health: HealthData(1),
    };
    sim.command(WorldCommand::SpawnEntity(ArchetypeEntityData::Player(data)))
        .expect("queue spawn");

    sim.apply_system_phases();
    assert!(sim.is_empty(), "nothing was spawned");
}

/// Spawns `count` particles whose `Position::x` holds their spawn order: `0.0, 1.0, …`.
fn spawn_tagged_particles(
    world: &mut MainWorld<NoOpPhaseEvents, CommandQueue>,
    count: u8,
) -> Vec<::sillyecs::EntityId> {
    (0..count)
        .map(|tag| {
            world.spawn_particle_with(
                PositionComponent::from(PositionData { x: f32::from(tag), y: 0.0 }),
                VelocityComponent::from(VelocityData::default()),
            )
        })
        .collect()
}

/// The `Position::x` tags of the particles, in storage order. Only particles are spawned, so
/// every position belongs to one.
fn particle_tags(world: &MainWorld<NoOpPhaseEvents, CommandQueue>) -> Vec<f32> {
    world.iter_positions().map(|position| position.x).collect()
}

/// Asserts that every ID still finds its own row after frontloading moved the rows around.
fn assert_locations_match(
    world: &MainWorld<NoOpPhaseEvents, CommandQueue>,
    ids: &[::sillyecs::EntityId],
) {
    for (tag, &id) in (0u8..).zip(ids) {
        let entity = world.get_particle_entity(id).expect("entity is still located");
        assert_eq!(entity.position.x, f32::from(tag), "entity {id} points at the wrong row");
    }
}

/// Regression: when the first entity failed the test, the backward pointer wrapped below zero
/// and the scan indexed `usize::MAX`. The scan must partition any input, including none or
/// all matching, and keep the entity locations right.
#[test]
fn frontload_scan_moves_matching_entities_to_the_front() {
    /// Which tags each case frontloads.
    const CASES: [fn(f32) -> bool; 4] = [
        |_| false,
        |_| true,
        |tag| tag % 2.0 == 0.0,
        |tag| tag >= 3.0,
    ];

    for count in [0, 1, 2, 5] {
        for keep in CASES {
            let mut world = world();
            let ids = spawn_tagged_particles(&mut world, count);

            let front = world.frontload_particles_by_scan(|entity: &ParticleEntityRef<'_>| {
                keep(entity.position.x)
            });

            let tags = particle_tags(&world);
            assert_eq!(front, tags.iter().filter(|&&tag| keep(tag)).count());
            assert!(tags[..front].iter().all(|&tag| keep(tag)), "{tags:?}");
            assert!(tags[front..].iter().all(|&tag| !keep(tag)), "{tags:?}");
            assert_locations_match(&world, &ids);
        }
    }
}

/// Regression: unsorted or repeated IDs frontloaded the wrong entities and miscounted.
#[test]
fn frontload_by_ids_handles_repeats_and_any_order() {
    let mut world = world();
    let ids = spawn_tagged_particles(&mut world, 5);

    let front = world.frontload_particles(&[ids[3], ids[0], ids[3]], None);

    assert_eq!(front, 2);
    let mut tags = particle_tags(&world)[..front].to_vec();
    tags.sort_by(f32::total_cmp);
    assert_eq!(tags, [0.0, 3.0]);
    assert_locations_match(&world, &ids);
}

/// Regression: `reset_frame_context` only reset the context, while the frame delta was measured
/// from the world's own timers, so the pause before it still fed the fixed-step accumulator.
#[test]
fn reset_frame_context_forgets_the_pause() {
    let step = SystemPhase::FIXED_UPDATE_SECS;
    let mut world = world();
    world.apply_system_phases();

    // Two and a half steps: without the reset, half a step would be left in the accumulator.
    std::thread::sleep(std::time::Duration::from_secs_f32(step * 2.5));
    let before = std::time::Instant::now();
    world.reset_frame_context();
    world.apply_system_phases();
    let elapsed = before.elapsed().as_secs_f32();

    let remainder = world.fixed_update_alpha() * step;
    assert!(remainder <= elapsed, "remainder {remainder} above the elapsed {elapsed}");
}
