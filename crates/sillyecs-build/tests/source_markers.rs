//! Checks the `// from ecs config: <kind> <name>` markers that name the configuration entry each
//! generated item comes from, so a compile error in the generated code can be traced back to the
//! entry that produced it.

use sillyecs_build::EcsCode;
use std::io::BufReader;

/// Renders the `full_coverage` fixture, which has an entry of every kind the markers name.
fn generate() -> String {
    let yaml = include_str!("fixtures/full_coverage/ecs.yaml");
    EcsCode::generate(BufReader::new(yaml.as_bytes()))
        .expect("the full_coverage fixture is valid")
        .module
}

/// Returns the first code line after each occurrence of `// from ecs config: <entry>`.
///
/// Comments, doc comments, attributes and blank lines between the marker and the item are
/// skipped, so the result is the item the marker belongs to, trimmed.
///
/// # Panics
/// Panics if the marker does not occur in `code`.
fn items_after<'a>(code: &'a str, entry: &str) -> Vec<&'a str> {
    let marker = format!("// from ecs config: {entry}");
    let lines: Vec<&str> = code.lines().map(str::trim).collect();

    let items: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| **line == marker)
        .map(|(index, _)| {
            lines[index + 1..]
                .iter()
                .copied()
                .find(|line| !is_preamble(line))
                .expect("a marker is followed by code")
        })
        .collect();

    assert!(!items.is_empty(), "no `{marker}` in the generated code");
    items
}

/// Whether `line` may sit between a marker and its item: a comment, an attribute or a blank line.
fn is_preamble(line: &str) -> bool {
    line.is_empty() || line.starts_with("//") || line.starts_with("#[")
}

/// Asserts that some marker for `entry` directly precedes an item starting with `item`.
fn assert_marks(code: &str, entry: &str, item: &str) {
    let items = items_after(code, entry);
    assert!(
        items.iter().any(|line| line.starts_with(item)),
        "no `{entry}` marker precedes `{item}`; marked items: {items:#?}"
    );
}

/// Each component's struct and its cross-archetype iterator name the component.
#[test]
fn components_are_marked() {
    let code = generate();
    assert_marks(&code, "component Position", "pub struct PositionComponent");
    assert_marks(
        &code,
        "component Position",
        "pub type PositionComponentIter",
    );
}

/// Each archetype's struct and its per-archetype trait impls name the archetype.
#[test]
fn archetypes_are_marked() {
    let code = generate();
    assert_marks(&code, "archetype Particle", "pub struct ParticleArchetype");
    assert_marks(
        &code,
        "archetype Particle",
        "impl GetEntityRef for ParticleArchetype",
    );
}

/// Systems, their per-archetype reads and their component lookups name the system.
#[test]
fn systems_are_marked() {
    let code = generate();
    assert_marks(&code, "system Step", "pub struct StepSystem");
    assert_marks(
        &code,
        "system Step (reads Decoration)",
        "pub struct StepDecorationReads",
    );
    assert_marks(
        &code,
        "system Step (lookup)",
        "pub trait StepComponentLookup",
    );
}

/// The phase runners mark where each system's block starts, so an error inside a long runner
/// method names the system.
#[test]
fn phase_runner_blocks_are_marked() {
    let code = generate();
    assert_marks(
        &code,
        "phase FixedUpdate",
        "fn apply_system_phase_fixed_update",
    );
    assert_marks(
        &code,
        "system Step",
        "let is_ready = self.systems.step.is_ready(",
    );
}

/// The world struct, each state field and each view struct name their entry.
#[test]
fn worlds_states_and_views_are_marked() {
    let code = generate();
    assert_marks(&code, "world Main", "pub struct MainWorld<E, Q>");
    assert_marks(&code, "state Input", "pub input:");
    assert_marks(&code, "view Movable", "pub struct MovableView");
}

/// Types generated for one entry each; every top-level item declaring or implementing them is
/// produced for that entry and must carry a marker.
const PER_ENTRY_TYPES: [&str; 5] = [
    "PositionComponent",
    "ParticleArchetype",
    "StepSystem",
    "MainWorld",
    "MovableView",
];

/// Returns the type a top-level item line declares or implements, or `None` for other lines.
///
/// For `impl Trait for Type` that is `Type`, for an inherent `impl Type` and for
/// `struct`/`enum`/`trait`/`type` declarations it is the declared name.
fn item_subject(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix("impl") {
        return Some(rest.rsplit_once(" for ").map_or_else(
            || rest.split_once("> ").map_or(rest, |(_, ty)| ty).trim(),
            |(_, ty)| ty,
        ));
    }

    let rest = line.strip_prefix("pub ").unwrap_or(line);
    ["struct ", "enum ", "trait ", "type "]
        .iter()
        .find_map(|keyword| rest.strip_prefix(keyword))
}

/// Every top-level item generated for an entry starts with a marker, not just the first item of
/// each entry, so the nearest marker above a per-entry item always names its entry.
#[test]
fn every_per_entry_item_is_marked() {
    let code = generate();
    let lines: Vec<&str> = code.lines().collect();

    let unmarked: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| {
            item_subject(line)
                .is_some_and(|ty| PER_ENTRY_TYPES.iter().any(|name| ty.starts_with(name)))
        })
        .filter(|(index, _)| {
            !lines[..*index]
                .iter()
                .rev()
                .take_while(|line| is_preamble(line.trim()))
                .any(|line| line.starts_with("// from ecs config: "))
        })
        .map(|(_, line)| *line)
        .collect();

    assert!(
        unmarked.is_empty(),
        "unmarked per-entry items: {unmarked:#?}"
    );
}
