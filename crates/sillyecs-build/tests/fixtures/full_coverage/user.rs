// Hand-written user-side stubs for the `full_coverage` compile fixture. Pairs
// with `ecs.yaml` in this directory; included from the synthetic library crate
// built by `tests/compile_generated.rs`.
//
// This module is a *sibling* of the generated code, like in a real game, so it
// only reaches the generated items' public API: systems are built with `From`,
// not through their private tuple fields.

use std::collections::HashMap;
use std::convert::Infallible;

// Exercises `paths.entity_location_map` pointing into the user crate (think
// `fxhash::FxHashMap`).
pub type LocationMap<K, V> = HashMap<K, V>;

// --- Component data structs ----------------------------------------------------
//
// The component template emits `pub struct XComponent(XData);` and impls
// `Deref<Target = XData>` etc., so each component named in the YAML needs a
// matching `XData` type that derives `Debug + Clone + Default`.

#[derive(Debug, Default, Clone)]
pub struct PositionData {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Default, Clone)]
pub struct VelocityData {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Default, Clone)]
pub struct HealthData(pub i32);

#[derive(Debug, Default, Clone)]
pub struct SpriteData(pub u32);

// Large on purpose: 1 KiB of vertex data makes `Decoration` dwarf the other archetypes.
#[derive(Debug, Default, Clone)]
pub struct MeshData(pub [[f32; 16]; 16]);

// --- States -------------------------------------------------------------------

/// Gates `HealSystem` and counts its phase hooks, so the runtime tests can see which ran.
#[derive(Debug, Default)]
pub struct InputState {
    /// Makes `HealSystem` report not-ready while `true`.
    pub paused: bool,
    /// How often `HealSystem::on_begin_phase` ran.
    pub begin_phase_calls: u32,
    /// How often `HealSystem::on_end_phase` ran.
    pub end_phase_calls: u32,
}

#[derive(Debug, Default)]
pub struct RendererState;

// --- System data + Default for system newtypes --------------------------------

#[derive(Debug, Default)]
pub struct StepSystemData;

#[derive(Debug, Default)]
pub struct HealSystemData;

#[derive(Debug, Default)]
pub struct DrawSystemData;

impl Default for StepSystem {
    fn default() -> Self {
        Self::from(StepSystemData)
    }
}

impl Default for HealSystem {
    fn default() -> Self {
        Self::from(HealSystemData)
    }
}

impl Default for DrawSystem {
    fn default() -> Self {
        Self::from(DrawSystemData)
    }
}

// --- System factory + CreateSystem impls --------------------------------------
//
// `Spin` and `Tint` are `stateless: true`: their data structs and `CreateSystem` impls are
// generated, so the factory only covers the stateful systems.

pub struct SystemFactory;

impl CreateSystem<StepSystem> for SystemFactory {
    fn create(&self) -> StepSystem {
        StepSystem::default()
    }
}

impl CreateSystem<HealSystem> for SystemFactory {
    fn create(&self) -> HealSystem {
        HealSystem::default()
    }
}

impl CreateSystem<DrawSystem> for SystemFactory {
    fn create(&self) -> DrawSystem {
        DrawSystem::default()
    }
}

// --- Apply<X>System impls -----------------------------------------------------
//
// The Apply traits provide defaults for every method, so the minimum a real
// consumer must spell out is `type Error`. That's what we do here.

impl ApplyStepSystem for StepSystem {
    type Error = Infallible;

    fn preflight(
        &mut self,
        _context: &::sillyecs::FrameContext,
        _lookup: &dyn StepComponentLookup,
        _velocities: &[VelocityComponent],
        _positions: &[PositionComponent],
    ) {
    }

    fn postflight(
        &mut self,
        _context: &::sillyecs::FrameContext,
        _lookup: &dyn StepComponentLookup,
        _velocities: &[VelocityComponent],
        _positions: &[PositionComponent],
    ) {
    }
}

impl ApplyHealSystem for HealSystem {
    type Error = Infallible;

    fn is_ready(&self, input: &InputState) -> bool {
        !input.paused
    }

    fn on_begin_phase(&mut self, input: &mut InputState) -> Result<(), Self::Error> {
        input.begin_phase_calls += 1;
        Ok(())
    }

    fn on_end_phase(&mut self, input: &mut InputState) -> Result<(), Self::Error> {
        input.end_phase_calls += 1;
        Ok(())
    }
}

// `Draw` and `Spin` are `fallible: false`: no `Error` type, and their hooks return `()`.
impl ApplyDrawSystem for DrawSystem {}

impl ApplySpinSystem for SpinSystem {
    fn on_begin_phase(&mut self) {}
}

impl ApplyTintSystem for TintSystem {
    type Error = Infallible;
}

// Steers every particle towards the sum of the decorations' positions, so the runtime test can
// see that the other archetype's columns arrive. `y` also counts the `Particle` rows and adds the
// first mesh's first vertex and the singleton player's `y`, so every read column is used.
impl ApplySteerSystem for SteerSystem {
    type Error = Infallible;

    fn apply_many(
        &mut self,
        velocities: &mut [VelocityComponent],
        decoration_reads: SteerDecorationReads<'_>,
        particle_reads: SteerParticleReads<'_>,
        player_reads: Option<SteerPlayerReads<'_>>,
    ) {
        let x: f32 = decoration_reads.positions.iter().map(|p| p.x).sum();
        let mesh = decoration_reads.meshes.first().map_or(0.0, |m| m.0[0][0]);
        let player = player_reads.map_or(0.0, |player| player.position.y);
        let y = particle_reads.positions.len() as f32 + mesh + player;
        for velocity in velocities {
            velocity.x = x;
            velocity.y = y;
        }
    }
}

// --- User command + queue -----------------------------------------------------
//
// Issue #39 explicitly calls for a non-trivial `WorldCommandQueue` with a real
// `UserCommand` enum. PR #37 / issue #37 were exactly the class of bug that
// surfaces only when `Q::UserCommand != NoUserCommand`.

#[derive(Debug, Clone)]
pub enum UserCommand {
    Heal { amount: i32 },
    Spawn,
}

// The runtime crate's queue serves any `WorldCommand<U>`; the generated
// `WorldCommandSender` / `WorldCommandReceiver` come from blanket impls over the
// runtime `CommandSender` / `CommandReceiver` traits it implements.

/// The fixture world's command queue.
pub type CommandQueue = ::sillyecs::CommandQueue<WorldCommand<UserCommand>>;

impl<E, Q> WorldUserCommandHandler for MainWorld<E, Q>
where
    Q: WorldUserCommand<UserCommand = UserCommand>,
{
    fn handle_user_command(&mut self, command: Self::UserCommand) {
        // Act on `Spawn` through the world's public API, so the runtime tests can
        // see that user commands arrive (and that a handler outside the generated
        // module can drive the world).
        match command {
            UserCommand::Spawn => {
                self.spawn_particle_with(
                    PositionComponent::new(PositionData::default()),
                    VelocityComponent::new(VelocityData::default()),
                );
            }
            UserCommand::Heal { .. } => {}
        }
    }
}

// The second world (issue #97) takes no user commands, so its handler ignores them.
impl<E, Q> WorldUserCommandHandler for SimWorld<E, Q>
where
    Q: WorldUserCommand<UserCommand = UserCommand>,
{
    fn handle_user_command(&mut self, _command: Self::UserCommand) {}
}

// --- Smoke construction -------------------------------------------------------
//
// Forces monomorphization of the generic `apply_system_phases*` family with a
// concrete `Q = CommandQueue` (real `UserCommand`) and `E = NoOpPhaseEvents`.
// Without an instantiation, some monomorphization-time bugs slip past
// `cargo check`.

#[allow(dead_code)]
pub fn smoke() {
    let factory = SystemFactory;
    let states = MainWorldStates::default();
    let queue = CommandQueue::new();
    let mut world: MainWorld<NoOpPhaseEvents, CommandQueue> =
        MainWorld::new(&factory, states, queue);

    // Stateless systems can be created by any factory, even `()`.
    let _spin: SpinSystem = CreateSystem::<SpinSystem>::create(&());
    world.apply_system_phases();
    world.par_apply_system_phases();
    world.apply_system_phase_render();
    world.par_apply_system_phase_render();
    world.request_update_phase();

    // Force monomorphization of the view accessors.
    let id = world.spawn_particle(ParticleEntityComponents {
        position: PositionComponent::new(PositionData::default()),
        velocity: VelocityComponent::new(VelocityData::default()),
    });
    let _view: Option<MovableView<'_>> = world.get_movable_view(id);
    let _view_mut: Option<MovableViewMut<'_>> = world.get_movable_view_mut(id);

    // The second world holds only `Particle` and has no states (issue #104).
    // It sets `parallel: false`, so it has only the sequential runner (issue #118).
    let mut sim: SimWorld<NoOpPhaseEvents, CommandQueue> = SimWorld::new(&factory, CommandQueue::new());
    sim.apply_system_phases();
}
