# sillyecs

A zero-overhead, compile-time-scheduled archetype ECS in Rust.
Started as a silly little ECS implementation, strives to be more.

[![Crates.io](https://img.shields.io/crates/v/sillyecs)](https://crates.io/crates/sillyecs)
[![License](https://img.shields.io/badge/license-EUPL--1.2%20OR%20MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/sunsided/sillyecs#license)

## Table of Contents

<!-- START doctoc generated TOC please keep comment here to allow auto update -->
<!-- DON'T EDIT THIS SECTION, INSTEAD RE-RUN doctoc TO UPDATE -->

- [Features](#features)
- [Installation](#installation)
- [Usage](#usage)
  - [NOVA Configuration](#nova-configuration)
  - [Stateless Systems](#stateless-systems)
  - [Multiple Worlds](#multiple-worlds)
  - [Cross-Archetype Reads](#cross-archetype-reads)
  - [Singleton Archetypes](#singleton-archetypes)
  - [Infallible Systems](#infallible-systems)
  - [Archetype Component Views](#archetype-component-views)
  - [Fixed Phases](#fixed-phases)
  - [Command Queue and Application-Specific Commands](#command-queue-and-application-specific-commands)
  - [Changing an Entity's Archetype](#changing-an-entitys-archetype)
  - [Entities or States for Bulk Data](#entities-or-states-for-bulk-data)
- [Examples](#examples)
  - [WGPU Shader Compilation](#wgpu-shader-compilation)
- [License](#license)

<!-- END doctoc generated TOC please keep comment here to allow auto update -->

## Features

`sillyecs` generates a fully monomorphized ECS at build time from a configuration file
(YAML, or [NOVA](#nova-configuration) with the `nova` feature). There is no
type-erased component storage, no dynamic dispatch in the hot path, and no runtime registration.
The runtime crate is intentionally tiny; nearly all behavior lives in the code that is generated
into your project.

- **Build-script codegen, no macros.** `sillyecs-build` runs in your `build.rs`, reruns only when
  the configuration changes, and writes plain Rust you can read in `OUT_DIR`. The configuration
  describes components, archetypes, views, systems, phases, worlds, and user states.
  `sillyecs-build` validates it (duplicate names, undefined references, cyclic system
  dependencies, archetype coverage, …) and emits strongly-typed Rust
  via [MiniJinja](https://crates.io/crates/minijinja) templates. Every generated item starts with
  a `// from ecs config: <kind> <name>` comment that points back to its configuration entry.
- **Archetype storage in Struct-of-Arrays layout.** Each archetype keeps a `Vec<EntityId>` and one
  `Vec<C>` per component, so systems iterate over contiguous component slices and stay
  cache-friendly.
- **Automatic system scheduling.** Per phase, the build crate analyzes each system's component
  reads/writes, user-state reads/writes, frame-context use, and explicit `run_after` edges, and
  emits groups of systems that can run in parallel (Kahn's algorithm). Every `run_after` edge is
  honored, and two systems that conflict on a resource (at least one of them writes it) never
  share a group. A writer runs before its readers unless a `run_after` chain says otherwise; when
  data dependencies form a cycle, the edge out of the alphabetically-greatest writer gives way:
  its reader runs first and sees the previous tick's data, and the build emits a
  `cargo:warning`; two systems that each read what the other writes count as such a cycle.
  Two systems that share only resources they both write run in alphabetical name order. Systems with `lookup` count as reading every
  component; `reads` entries count as reads of the components they list. Within-group order is also sorted by name, so scheduling is independent of the order
  in which systems appear in the configuration; only renaming a system affects it. Contradictory `run_after`
  edges (a cycle) and cross-phase `run_after` edges are rejected at build time, the former with
  the full offending path.
- **Sequential and Rayon-parallel execution paths.** Every phase gets both
  `apply_system_phase_X()` and `par_apply_system_phase_X()` variants, unless the world sets
  `parallel: false`.
- **Multiple worlds.** A configuration can declare several worlds; each stores only its own
  archetypes and runs only the systems, phases and states they need.
- **Stateless and infallible systems.** `stateless: true` generates a system's data struct and
  factory impl; `fallible: false` drops the `Error` type from its hooks.
- **Rich phase lifecycle.** Each system exposes `is_ready` → `on_begin_phase` → optional
  `preflight` → `apply_single`/`apply_many`/`apply_all` → optional `postflight` → `on_end_phase`,
  with phase-level `on_begin_phase`/`on_end_phase` events on top.
- **Fine-grained state access.** User states declared with `use: …` can be configured per
  lifecycle hook (`check`, `begin_phase`, `preflight`, `system`, `postflight`, `end_phase`) as
  `none`/`read`/`write`. Generated signatures match exactly; the scheduler accounts for state
  conflicts the same way it accounts for component conflicts.
- **Flexible phase types.** Phases can be `manual` (caller drives them), `on_request` (atomic
  request flag, swap-on-read), or fixed-step with an accumulator loop (`60 Hz` / `0.016 s`
  syntax). `manual` cannot be combined with `on_request` or `fixed`.
  Each fixed phase gets a `<phase>_alpha()` world method (e.g. `fixed_update_alpha()`) that
  returns the leftover accumulator time as a `0.0..1.0` fraction of the step, for render
  interpolation.
- **Deferred world commands.** Spawn, despawn, and user-defined commands flow through the
  runtime's `CommandQueue`, or any queue implementing the `CommandSender`/`CommandReceiver` traits.
  Failed queued spawns and despawns are logged via `tracing` and dropped. Commands are drained before and after
  each phase, not between systems.
- **`NonZeroU64` IDs.** `ArchetypeId`, `SystemId`, `WorldId`, and `EntityId` are niche-optimized
  enums with `const` value tables and `Display` impls.
- **Cross-archetype component iteration.** For every component, generated traits
  (`IterXComponents`, `IterMutXComponents`, `IterXEntities`) yield flat iterators over every
  archetype that carries it.
- **Cross-archetype reads.** A system's `reads` entries hand it read-only column slices of other
  archetypes, or of the other rows of the archetype it iterates.
- **Singleton archetypes.** `singleton: true` limits an archetype to one entity per world, with a
  fallible spawn and a direct `world.<archetype>()` accessor.
- **Archetype component views.** A `views:` block names a fixed subset of components shared
  across multiple archetypes. The build crate auto-resolves which archetypes qualify (any whose
  component set is a superset of the view). Generated `ViewAccess` / `ViewAccessMut` traits expose
  `get_<view>_view(EntityId)` and `get_<view>_view_mut(EntityId)`: one entity-location lookup,
  one archetype match, all view components by index - no further map lookups.
- **Entity frontloading.** Archetypes support `frontload`/`frontload_by_indices_sorted`/
  `frontload_scan` to partition entities (e.g. for quadtree-driven culling) without breaking the
  archetype invariants.
- **Pluggable entity location map.** The entity → archetype/index lookup defaults to
  `std::collections::HashMap`; set `paths.entity_location_map` to drop in `fxhash`, `ahash`, or
  anything else.
- **Optional unchecked accessors.** Setting `allow_unsafe: true` enables `get_*_unchecked`
  variants for hot loops; the default safe paths remain available.

## Installation

`sillyecs` is a mainly build-time dependency (`sillyecs-build`) that comes with a utility crate (`sillyecs`).
To use them, add this to your `Cargo.toml`:

```toml
[dependencies]
sillyecs = "0.4.0"

[build-dependencies]
sillyecs-build = "0.4.0"
```

The generated code is `include!`d into your crate and refers to `::sillyecs` by path, so `sillyecs`
must be a direct dependency of the crate that includes it. Besides the runtime types
(`::sillyecs::EntityId`, `::sillyecs::FrameContext`, …), it re-exports `rayon` (for the parallel
phase runners, `par_apply_system_phases` and friends) and `tracing` (for logging in command handling
and phase hooks), so neither needs to be added separately. Install a `tracing` subscriber in your
application to see the generated code's log output.

For browser builds (`wasm32-unknown-unknown`), enable the `wasm` feature. Frame timing uses
`sillyecs::Instant`, which is `std::time::Instant` by default; `std::time::Instant::now()` panics in the
browser, so the feature swaps in [`web-time`](https://crates.io/crates/web-time). It also enables Rayon's
`web_spin_lock`, which is needed when running multithreaded via
[`wasm-bindgen-rayon`](https://github.com/RReverser/wasm-bindgen-rayon). Without that setup, Rayon
runs the parallel phase runners on the current thread.

```toml
[dependencies]
sillyecs = { version = "0.4.0", features = ["wasm"] }
```

## Usage

Use `sillyecs` in your `build.rs`:

```rust
use sillyecs_build::EcsCode;
use std::fs::File;
use std::io::BufReader;

fn main() -> eyre::Result<()> {
    println!("cargo:rerun-if-changed=ecs.yaml");

    let file = File::open("ecs.yaml").expect("Failed to open ecs.yaml");
    let reader = BufReader::new(file);
    EcsCode::generate(reader)?.write_files()?;
    Ok(())
}
```

Define your ECS components and systems in a YAML file (or in [NOVA](#nova-configuration)):

```yaml
# ecs.yaml
states:
  - name: WgpuRender
    description: The WGPU render state; will be initialized in the Render phase hooks

components:
  - name: Position
  - name: Velocity
  - name: Health
  - name: Collider

archetypes:
  - name: Particle
    description: A particle system particle.
    components:
      - Position
      - Velocity

  - name: Player
    components:
      - Position
      - Velocity
      - Health

  - name: ForegroundObject
    components:
      - Position
      - Collider

  - name: BackgroundObject
    components:
      - Position

views:
  - name: Movable        # auto-resolves to Particle and Player (both have Position + Velocity)
    components:
      - Position
      - Velocity

phases:
  - name: Startup
  - name: FixedUpdate
    fixed: 60 Hz  # or "0.01666 s"; see "Fixed Phases" below for the step length
  - name: Update
  - name: Render
    manual: true        # Require manual call to world.apply_system_phase_render()
    # Alternatively, instead of `manual`:
    # on_request: true  # call world.request_render_phase() to allow execution (resets atomically)
    states:
      - use: WgpuRender    # Use state in phase begin/end hooks
        begin_phase: write # optional: none|read|write, defaults to read
        end_phase: write   # optional: none|read|write

systems:
  - name: Physics
    phase: FixedUpdate
    context: true
    run_after: [ ]    # optional
    preflight: true  # optional, extra scan before system run
    postflight: true # optional, extra scan after system run
    lookup: # optional
      - Position     # read Position of other entities by ID in pre- or postflight
    inputs:
      - Velocity
    outputs:
      - Position

  - name: Render
    phase: Render
    states:
      - use: WgpuRender
        default: none      # The default for the below values; optional: none|read|write, defaults to read
        check: read        # optional: none|read|write
        begin_phase: none  # optional: none|read|write
        system: write      # optional: none|read|write
        end_phase: none    # optional: none|read|write
    inputs:
      - Position

  - name: Spin
    phase: Update
    stateless: true    # optional: generate the system data and factory impl
    fallible: false    # optional: no `Error` type, hooks return `()`; defaults to true
    outputs:
      - Velocity

worlds:
  - name: Main
    parallel: true     # optional: generate the `par_apply_*` phase runners; defaults to true
    archetypes:
      - Particle
      - Player
      - ForegroundObject
      - BackgroundObject

# Optional, if you're feeling lucky
allow_unsafe: true

# Optional: where the generated code finds your types (see below)
paths:
  components: crate::game   # PositionData, VelocityData, ...
  states: crate::game       # WgpuRenderState
  systems: crate::game      # PhysicsSystemData, RenderSystemData
  entity_location_map: fxhash::FxHashMap  # defaults to ::std::collections::HashMap
```

Include the generated code as a module:

```rust
// src/main.rs or src/lib.rs
sillyecs::include_ecs!(); // declares `pub mod ecs`

// or choose the name, visibility and docs:
sillyecs::include_ecs!(
    /// The game's ECS.
    pub(crate) mod engine
);
```

The generated code refers to your component data, states and system data. With `paths` set, it
uses those module paths (`crate::game::PositionData`), so the generated module needs no imports and
your code can live anywhere in the crate. Your types must be visible from the generated module,
and at least as visible as the generated items exposing them. Without `paths`, it uses the bare
names and looks them up in the parent of the generated module, i.e. where you invoke the macro.

<details>
<summary>Including the four files by hand</summary>

`build.rs` also writes the generated code as four files, for setups that include them directly:

```rust
include!(concat!(env!("OUT_DIR"), "/components_gen.rs"));
include!(concat!(env!("OUT_DIR"), "/archetypes_gen.rs"));
include!(concat!(env!("OUT_DIR"), "/systems_gen.rs"));
include!(concat!(env!("OUT_DIR"), "/world_gen.rs"));
```

Without `paths`, bring the user types into scope at the include site (e.g. `use crate::game::*;`).

</details>

Your code only needs the generated items' public API: build systems with
`PhysicsSystem::from(PhysicsSystemData { .. })` and components with `PositionComponent::new(..)`,
and reach their data through `Deref`/`DerefMut`.

The generated items carry their own lint allows, so the files compile without warnings under strict
lint settings (`unsafe_code`, `unused_qualifications`, `clippy::pedantic`, ...) and need no allow
list on the surrounding module. The compiler will tell you which traits and functions to implement.
To trace an error in the generated code back to your configuration, look for the nearest
`// from ecs config: <kind> <name>` comment above it (e.g. `archetype Player`): every item
generated for a component, archetype, system, phase, state, view or world starts with one.

### NOVA Configuration

With the `nova` feature, `sillyecs-build` also reads the configuration in
[NOVA](https://novafile.dev/) text syntax. The structure and the keys are the same as in the YAML
file. The configuration is checked against the bundled schema
([`schema/ecs.novs`](crates/sillyecs-build/schema/ecs.novs), also available as
`sillyecs_build::ECS_SCHEMA`) before the ECS is generated. The feature needs Rust 1.95.

```toml
[build-dependencies]
sillyecs-build = { version = "0.4.0", features = ["nova"] }
```

```rust
println!("cargo:rerun-if-changed=ecs.nova");

let file = File::open("ecs.nova").expect("Failed to open ecs.nova");
EcsCode::generate_nova(BufReader::new(file))?.write_files()?;
```

```
# ecs.nova
@schema sillyecs@2.0.0

components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
# ...
```

`nvf convert ecs.yaml --to nova -o ecs.nova` converts an existing YAML file. To check the file in
your editor or with `nvf validate`, save the schema next to it.

### Stateless Systems

Every system wraps a `<Name>SystemData` struct, and `World::new` takes a factory implementing
`CreateSystem<<Name>System>` for each system. For systems that keep no state of their own, set
`stateless: true` and the generator emits both: a unit `SpinSystemData` struct and a blanket
`CreateSystem<SpinSystem>` impl for every type. Your factory then only covers the stateful systems:

```rust
pub struct SystemFactory;

impl CreateSystem<PhysicsSystem> for SystemFactory {
    fn create(&self) -> PhysicsSystem {
        PhysicsSystem::from(PhysicsSystemData::default())
    }
}

// ... likewise for `RenderSystem`.
// `Spin` needs no factory impl; writing one is a conflicting-impl error.
let world = MainWorld::new(&SystemFactory, states, queue);
```

If every system of a world is stateless, any value works as the factory, e.g. `MainWorld::new(&(), states, queue)`.

### Multiple Worlds

A configuration can declare more than one world. Each world gets only what its archetypes need:

- It stores only the archetypes listed under its `archetypes`.
- It runs a system only if the system iterates one of those archetypes. The system skips the
  archetypes the world does not hold: `apply_all` gets an empty slice for each of them, and a
  `reads` entry for such an archetype gets empty slices.
- It runs a phase only if one of its systems runs in it. A phase in which no world runs a system
  runs in every world, for its phase events. With one world, the world runs every phase.
- Its `<World>States` holds the states its systems use, plus the states its phases pass to the
  phase events. A world that needs no state has no `states` field and no `states` argument.

Set `parallel: false` on a world to leave out its Rayon phase runners, `par_apply_system_phases`
and `par_apply_system_phase_*`, and keep only the sequential ones. The parallel runners cost
compile time even when nothing calls them: in one measured game, they were 7% of the generated
lines but made `cargo check` of the generated crate 17% slower (see
[#85](https://github.com/sunsided/sillyecs/issues/85)).

```yaml
worlds:
  - name: Main
    parallel: false
    archetypes: [Particle]
```

### Cross-Archetype Reads

A system iterates every archetype holding all of its `inputs` and `outputs`. To also see the
components of *another* archetype while doing so, list them under `reads`:

```yaml
systems:
  - name: Traffic
    phase: FixedUpdate
    inputs: [Speed, CarModel]
    outputs: [TrackPosition]
    reads:
      - archetype: Player
        components: [TrackPosition, Speed, Driver]
```

Each entry becomes a struct of read-only column slices, named after the system and the archetype,
which `apply_many` and `apply_single` receive as `<archetype>_reads`, after the outputs:

```rust
// Generated:
pub struct TrafficPlayerReads<'a> {
    pub track_positions: &'a [TrackPositionComponent],
    pub speeds: &'a [SpeedComponent],
    pub drivers: &'a [DriverComponent],
}

impl ApplyTrafficSystem for TrafficSystem {
    type Error = Infallible;

    fn apply_many(
        &mut self,
        speeds: &[SpeedComponent],
        car_models: &[CarModelComponent],
        track_positions: &mut [TrackPositionComponent],
        player_reads: TrafficPlayerReads<'_>,
    ) {
        // Index `i` of every slice in `player_reads` is the same player entity.
        let player = player_reads.track_positions.first();
        // ...
    }
}
```

The slices hold the archetype's state at the time the system runs, not a copy from an earlier
step, and they are empty if the world does not contain the archetype. `preflight` and
`postflight` don't receive them; use `lookup` there.

For scheduling, a `reads` entry counts as a read of the listed components, exactly like `inputs`:
the system runs after their writers and never shares a parallel group with them. Unlike `lookup`,
it does not count as a read of every component.

The build rejects an entry that names an unknown archetype, lists no components, lists a
component the archetype doesn't hold, or repeats an archetype or component. It also rejects reading
one of the system's `outputs` from an archetype the system iterates, since that column is already
borrowed mutably; use the `outputs` slice instead. Reading the `inputs` or other columns of an
iterated archetype is allowed.

#### Reading Peer Rows of the Iterated Archetype

The same mechanism gives a system read-only access to the *other* entities of the archetype it
iterates, such as traffic cars steering around each other. List the archetype under `reads` with
components that are not among the system's `outputs`:

```yaml
systems:
  - name: Avoid
    phase: FixedUpdate
    inputs: [TrackPosition]
    outputs: [Steering]
    reads:
      - archetype: Car
        components: [TrackPosition, Speed]
```

Assuming only `Car` holds `Steering`, `apply_many` is called once per step, with the full `Car`
columns.
The read slices view those same columns, so row `i` of `car_reads` is the same entity as row `i`
of `track_positions` and `steerings`:

```rust
impl ApplyAvoidSystem for AvoidSystem {
    type Error = Infallible;

    fn apply_many(
        &mut self,
        track_positions: &[TrackPositionComponent],
        steerings: &mut [SteeringComponent],
        car_reads: AvoidCarReads<'_>,
    ) {
        for (i, (own, steering)) in track_positions.iter().zip(steerings).enumerate() {
            let others = car_reads.track_positions.iter().zip(car_reads.speeds);
            for (j, (other, speed)) in others.enumerate() {
                if i == j {
                    continue; // Row `i` of `car_reads` is this car.
                }
                // Steer away from `other`, taking its `speed` into account ...
            }
        }
    }
}
```

`apply_many` is called once per iterated archetype. The alignment holds only in the call for the
archetype named under `reads`: if other archetypes also hold all of the system's `inputs` and
`outputs`, their calls get their own columns while the read slices still view `Car`. The default
`apply_many` passes the whole `car_reads` to `apply_single` for every row, but not the row's
index, so peer reads that need to skip the current entity belong in `apply_many`.

This is the answer to reading peer rows: no separate mechanism exists. A row index is valid only
within the call it was read in, which is enough for a spatial index of row numbers rebuilt on every
step instead of copied components. Spawns append rows, and despawns swap-remove them, moving the
archetype's last entity into the freed row. Queued spawn and despawn commands are handled before
and after phases, never between system runs; calls such as `despawn_by_id` act on the world
directly. There is no generation counter to detect stale indices kept across calls; keep
`EntityId`s instead.

### Singleton Archetypes

An archetype with `singleton: true` holds at most one entity, such as the player or the camera.
Nothing spawns it for you: it starts out empty, and you spawn and despawn it like any other entity.

```yaml
archetypes:
  - name: Player
    components: [TrackPosition, Speed, Driver]
    singleton: true
```

This changes the generated API of that archetype only:

- `world.spawn_player(..)` and `world.spawn_player_with(..)` return
  `Result<EntityId, sillyecs::SingletonExists>` and fail while the player exists. The error names
  the existing entity. Despawn it first to spawn a new one.
- The archetype has no `Spawn` impl and no `spawn_into`, since their signatures cannot report the
  error. A queued `WorldCommand::SpawnEntity` of an existing singleton is logged via `tracing` and
  dropped.
- `world.player()` returns the entity as `Option<PlayerEntityRef>`, `None` while it doesn't exist.
- A [cross-archetype read](#cross-archetype-reads) of the archetype gets its one row instead of
  slices: the struct holds references to the components, and the hooks receive it as an `Option`,
  `None` while the entity doesn't exist or if the world doesn't contain the archetype.

```rust
// Generated:
pub struct TrafficPlayerReads<'a> {
    pub track_position: &'a TrackPositionComponent,
    pub speed: &'a SpeedComponent,
    pub driver: &'a DriverComponent,
}

// In `apply_many` and `apply_single`:
//     player_reads: Option<TrafficPlayerReads<'_>>,
```

The limit holds per world. A singleton archetype's accessor is named after the archetype, so an
archetype whose name clashes with a world method (e.g. `Len`) fails to compile.

### Infallible Systems

The `on_begin_phase` and `on_end_phase` hooks of a system return `Result<(), Self::Error>`, so every
`Apply<Name>System` impl declares an `Error` type, failures are logged via `tracing`, and a failed
`on_begin_phase` skips the system for that phase. Systems that cannot fail set `fallible: false`:
their trait has no `Error` type and the hooks return `()`.

```rust
impl ApplySpinSystem for SpinSystem {
    // No `type Error = Infallible;` needed.
    fn on_begin_phase(&mut self) {}
}
```

### Archetype Component Views

A view names a fixed component subset shared by multiple archetypes. With the `Movable` view from
the example above, the world exposes a single-lookup accessor:

```rust
// One entity-location lookup, one archetype match, both components by index.
if let Some(view) = world.get_movable_view(entity_id) {
    println!("pos={:?} vel={:?}", view.position, view.velocity);
}

// Mutable access:
if let Some(mut view) = world.get_movable_view_mut(entity_id) {
    view.velocity.x *= 0.9;
}
```

Compare to the pre-views approach, which required two separate map lookups:

```rust
// Before views: two lookups, two archetype matches.
let pos = world.get_position_component(entity_id);
let vel = world.get_velocity_component(entity_id);
```

### Fixed Phases

A phase with `fixed: 60 Hz` (or `fixed: 0.01666 s`) runs on an accumulator: each frame adds the
elapsed time, and the phase runs once per full step in the accumulator. Depending on the frame
time, it runs several times in a frame or not at all.

Don't hardcode the step length (e.g. `1.0 / 60.0`) in your systems; it would drift from the
configuration. The generated `SystemPhase` carries it as constants per fixed phase:

```rust
let dt: f32 = SystemPhase::FIXED_UPDATE_SECS; // 1/60 for `fixed: 60 Hz`
let hz: f32 = SystemPhase::FIXED_UPDATE_HZ;   // 60
let dt = SystemPhase::FixedUpdate.fixed_secs(); // Some(..), None for non-fixed phases
```

Systems with `context: true` also get it from the frame context, as `fixed_time_secs`:

```rust
impl ApplyPhysicsSystem for PhysicsSystem {
    type Error = Infallible;

    fn apply_single(
        &mut self,
        context: &FrameContext,
        velocity: &VelocityComponent,
        position: &mut PositionComponent,
    ) {
        position.x += velocity.x * context.fixed_time_secs;
    }
}
```

`apply_system_phases()` and `par_apply_system_phases()` set `fixed_time_secs` to the phase's
`<PHASE>_SECS` before its accumulator loop and reset it to `0.0` afterwards, so it holds the step
length only while a fixed phase runs. A fixed phase that is also `manual` runs only when you call
`apply_system_phase_<phase>()`, which skips the accumulator and doesn't set `fixed_time_secs`;
use the `SystemPhase` constant there. `delta_time_secs` is the time since the phase last started,
not the step length, so don't use it inside a fixed phase.

### Command Queue and Application-Specific Commands

The world takes a command queue for spawn, despawn and user commands. The runtime crate ships one:
`sillyecs::CommandQueue<C>`, an unbounded FIFO queue behind a `Mutex` that works for any
`WorldCommand<U>`. It is `Send + Sync`, so the parallel phase runners accept it, and its `send` and
`recv` never fail (`type Error = Infallible`):

```rust
#[derive(Debug)]
enum MyUserCommand {
    Pause,
}

type MyWorld = MainWorld<NoOpPhaseEvents, sillyecs::CommandQueue<WorldCommand<MyUserCommand>>>;

let mut world: MyWorld = MainWorld::new(&SystemFactory, states, sillyecs::CommandQueue::new());
world.command(WorldCommand::User(MyUserCommand::Pause))?;
```

For each world, the `WorldUserCommandHandler` trait must be implemented:

```rust
impl<E, Q> WorldUserCommandHandler for MainWorld<E, Q>
where
    Q: WorldUserCommand<UserCommand = MyUserCommand>,
{
    fn handle_user_command(&mut self, command: Self::UserCommand) {
        match command {
            MyUserCommand::Pause => { /* ... */ }
        }
    }
}
```

A world without user commands still needs its queue: systems with `commands: true` send spawn and
despawn commands through it. Set `user_commands: false` on the world, and use
`core::convert::Infallible` as the user command type. The generator then emits the
`WorldUserCommandHandler` impl for you:

```yaml
worlds:
  - name: Main
    user_commands: false
    archetypes: [Particle]
```

```rust
type MyWorld = MainWorld<NoOpPhaseEvents, sillyecs::CommandQueue<WorldCommand<Infallible>>>;

let world: MyWorld = MainWorld::new(&SystemFactory, states, sillyecs::CommandQueue::new());
```

With `user_commands: false`, a hand-written `WorldUserCommandHandler` for that world is a
conflicting-impl error; remove the flag to handle user commands yourself.

To use a different queue, implement the runtime traits `sillyecs::CommandSender` and
`sillyecs::CommandReceiver` for it; the generated `WorldCommandSender`/`WorldCommandReceiver`
follow from blanket impls. Because the runtime traits don't mention any generated type, a generic
queue can implement them once for any command type, e.g. in a support crate. Below is an example
based on [`crossbeam-channel`](https://docs.rs/crossbeam/latest/crossbeam/channel):

```rust
struct ChannelQueue<C> {
    sender: crossbeam_channel::Sender<C>,
    receiver: crossbeam_channel::Receiver<C>,
}

impl<C> ChannelQueue<C> {
    pub fn new() -> Self {
        let (sender, receiver) = crossbeam_channel::unbounded();
        Self { sender, receiver }
    }
}

impl<C> sillyecs::CommandSender for ChannelQueue<C> {
    type Command = C;
    type Error = crossbeam_channel::SendError<C>;

    fn send(&self, command: C) -> Result<(), Self::Error> {
        self.sender.send(command)
    }
}

impl<C> sillyecs::CommandReceiver for ChannelQueue<C> {
    type Command = C;
    type Error = crossbeam_channel::TryRecvError;

    fn recv(&self) -> Result<Option<C>, Self::Error> {
        match self.receiver.try_recv() {
            Ok(command) => Ok(Some(command)),
            Err(crossbeam_channel::TryRecvError::Empty) => Ok(None),
            Err(error) => Err(error),
        }
    }
}
```

### Changing an Entity's Archetype

An entity's archetype is fixed when it is spawned; there is no operation that moves an entity to
another archetype. Two patterns cover the need:

**Despawn and respawn.** Remove the entity and spawn a new one, carrying the components over, in
the target archetype. The new entity gets a new `EntityId`, so every stored reference to the old
ID goes stale: `get_*` accessors return `None` for it. Do it in one place that sees both IDs, e.g.
a user command handled by the world, where `despawn_by_id` and `spawn_<archetype>` act at once
and return the new ID:

```rust
#[derive(Debug)]
enum MyUserCommand {
    /// Moves a `ForegroundObject` to the background.
    SendToBackground(EntityId),
}

impl<E, Q> WorldUserCommandHandler for MainWorld<E, Q>
where
    Q: WorldUserCommand<UserCommand = MyUserCommand>,
{
    fn handle_user_command(&mut self, command: Self::UserCommand) {
        match command {
            MyUserCommand::SendToBackground(id) => {
                // Requires `PositionData: Clone`.
                let Some(position) = self.get_position_component(id).map(|p| PositionData::clone(p))
                else {
                    return; // The entity is already gone.
                };
                if self.despawn_by_id(id).is_ok() {
                    let new_id = self.spawn_background_object(BackgroundObjectEntityData { position });
                    // Update whatever stored `id` to `new_id` here.
                }
            }
        }
    }
}
```

Systems with `commands: true` can send `WorldCommand::DespawnEntity(id)` and
`WorldCommand::SpawnEntity(ArchetypeEntityData::BackgroundObject(..))` instead. Commands are
applied before and after each phase, not between systems, so the old entity stays visible to the
rest of the phase. The sender never learns the new ID, and a `DespawnEntity` for an ID that no
longer exists is logged via `tracing` and dropped, while the queued spawn still happens;
`despawn_by_id` returns the error instead. A queued `SpawnEntity` of an archetype the world lacks
is logged and dropped as well.

**One archetype, kind in the data.** If the entity changes kind often or other entities refer to
it by ID, keep it in one archetype and express the kind as component data: an enum field or a
dedicated component (`VehicleModel::Car`, `VehicleModel::Train`), and let systems branch on it.
The `EntityId` stays stable. The cost: every kind carries the union of the components, and
systems can no longer select kinds by archetype.

### Entities or States for Bulk Data

Large collections, such as thousands of track sections or wall segments, can be entities or a
`Vec` inside a state. Rule of thumb:

- **Use a state** for static or bulk data that is processed as a whole: loaded once, read by
  systems or the renderer as one collection, no items spawned or despawned on their own, and no
  system that runs per item. A state is passed whole to the systems and hooks that declare it,
  and the scheduler treats it as one resource.
- **Use entities** for things systems iterate one by one, that are spawned and despawned
  individually, or that need per-item components (and the per-component iterators, lookups and
  views that come with them).

Entities cost an `EntityId` and an entity-location map entry each; a `Vec` in a state costs
nothing beyond its items, but you manage indexing and change tracking yourself.

## Examples

### WGPU Shader Compilation

Define the `WgpuRender` state, the `WgpuShader` component, a `WgpuShader` archetype that holds it, a `WgpuReinit`
system phase and a `WgpuInitShader` system that uses the state to update the component. The generated code is
included as `crate::engine` (`sillyecs::include_ecs!(pub(crate) mod engine)`), your types live in `crate::game`:

```yaml

allow_unsafe: true

states:
  - name: WgpuRender
    description: The WGPU render state (e.g. device, queue, ...)

components:
  - name: WgpuShader

worlds:
  - name: Main
    archetypes:
      - WgpuShader

archetypes:
  - name: WgpuShader
    components:
      - WgpuShader

phases:
  - name: WgpuReinit
    manual: true

systems:
  - name: WgpuInitShader
    phase: WgpuReinit
    states:
      - use: WgpuRender
        default: none
        check: read
        system: write
    outputs:
      - WgpuShader

paths:
  components: crate::game
  states: crate::game
  systems: crate::game
```

Implement `WgpuShaderData` to hold shader definitions and the handle:

```rust
use wgpu::{ShaderModule, ShaderModuleDescriptor};

#[derive(Debug, Clone)]
pub struct WgpuShaderData {
    pub descriptor: ShaderModuleDescriptor<'static>,
    pub module: Option<ShaderModule>
}

impl WgpuShaderData {
    pub const fn new(descriptor: ShaderModuleDescriptor<'static>) -> Self {
        Self { descriptor, module: None }
    }
}
```

Implement the `WgpuInitShaderSystem` to compile and upload the shader:

```rust
use std::convert::Infallible;
use wgpu_resource_manager::DeviceId;
use crate::engine::{ApplyWgpuInitShaderSystem, CreateSystem, WgpuInitShaderSystem, WgpuShaderComponent};

#[derive(Debug, Default)]
pub struct WgpuInitShaderSystemData {
    device_id: DeviceId
}

/// Your factory for the stateful systems, passed to `MainWorld::new`.
pub struct SystemFactory;

impl CreateSystem<WgpuInitShaderSystem> for SystemFactory {
    fn create(&self) -> WgpuInitShaderSystem {
        WgpuInitShaderSystem::from(WgpuInitShaderSystemData::default())
    }
}

// `WgpuRenderState` is your own state type (`Debug + Default`), next to this code.
impl ApplyWgpuInitShaderSystem for WgpuInitShaderSystem {
    type Error = Infallible;

    fn is_ready(&self, gpu: &WgpuRenderState) -> bool {
        gpu.is_ready()
    }

    fn apply_many(&mut self, gpu: &mut WgpuRenderState, shaders: &mut [WgpuShaderComponent]) {
        let Ok(device) = gpu.device() else {
            return;
        };

        let device_changed = device.id() != self.device_id;
        self.device_id = device.id();

        for shader in shaders {
            // Skip over all already initialized shaders.
            if shader.module.is_some() && !device_changed {
                continue;
            }

            let module = device.device().create_shader_module(shader.descriptor.clone());
            shader.module = Some(module);
        }
    }
}
```

In your world, you can now instantiate shaders and get them back:

```rust
use wgpu::include_wgsl;
use crate::engine::{EntityAccess, MainWorld, WgpuShaderEntityData, WgpuShaderEntityRef};

fn register_example_shader<E, Q>(world: &mut MainWorld<E, Q>) -> WgpuShaderEntityRef<'_> {
    let entity_id = world.spawn_wgpu_shader(WgpuShaderEntityData {
        wgpu_shader: WgpuShaderData::new(include_wgsl!("shader.wgsl")),
    });

    // Get it back
    world.get_wgpu_shader_entity(entity_id).unwrap()
}
```

Since the phase is marked manual, it has to be called explicitly:

```rust
use crate::engine::{SystemPhaseEvents, WorldCommandQueue, WorldUserCommandHandler};

fn initialize_gpu_resources<E, Q>(world: &mut MainWorld<E, Q>)
where
    E: SystemPhaseEvents,
    Q: WorldCommandQueue,
    MainWorld<E, Q>: WorldUserCommandHandler<UserCommand = Q::UserCommand>,
{
    world.apply_system_phase_wgpu_reinit();
}
```

## License

Licensed under any of

- European Union Public Licence 1.2 ([`LICENSE-EUPL`](https://github.com/sunsided/sillyecs/blob/main/LICENSE-EUPL))
- MIT license ([`LICENSE-MIT`](https://github.com/sunsided/sillyecs/blob/main/LICENSE-MIT))
- Apache License 2.0 ([`LICENSE-APACHE`](https://github.com/sunsided/sillyecs/blob/main/LICENSE-APACHE))

at your option (`EUPL-1.2 OR MIT OR Apache-2.0`).
