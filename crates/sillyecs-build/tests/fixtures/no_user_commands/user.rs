// Hand-written user-side stubs for the `no_user_commands` compile fixture. Pairs
// with `ecs.yaml` in this directory. There is no user command type, no queue and
// no `WorldUserCommandHandler` impl here: the world uses the runtime crate's
// queue, and `user_commands: false` generates the handler.

use std::convert::Infallible;

#[derive(Debug, Default, Clone)]
pub struct PositionData(pub f32);

impl ApplyDriftSystem for DriftSystem {
    type Error = Infallible;
}

/// The world's command queue: the runtime crate's, with no user commands.
pub type Queue = ::sillyecs::CommandQueue<WorldCommand<Infallible>>;

/// The world, as a game would name it.
pub type World = MainWorld<NoOpPhaseEvents, Queue>;

/// Forces monomorphization of the sequential and parallel phase runners.
#[allow(dead_code)]
pub fn smoke() {
    let mut world = World::new(&(), Queue::default());
    world.apply_system_phases();
    world.par_apply_system_phases();
}
