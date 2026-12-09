//! Validation of phase definitions that must fail with an [`EcsError`] instead of panicking.

use sillyecs_build::{EcsCode, EcsError};
use std::io::BufReader;

/// Regression for issue #111: a phase `states` entry that names an undeclared state used to
/// pass validation and only failed later, when the generated code did not compile.
#[test]
fn phase_with_undeclared_state_is_rejected() {
    const YAML: &str = r"
states:
  - name: WgpuRender
components:
  - name: Position
archetypes:
  - name: Particle
    components: [Position]
worlds:
  - name: Main
    archetypes: [Particle]
phases:
  - name: Render
    states:
      - use: WgpuRendr
systems:
  - name: Draw
    phase: Render
    inputs: [Position]
";

    let Err(err) = EcsCode::generate(BufReader::new(YAML.as_bytes())) else {
        panic!("a phase that uses an undeclared state must fail");
    };

    match err {
        EcsError::MissingStateInPhase { phase, state } => {
            assert_eq!(phase, "Render");
            assert_eq!(state, "WgpuRendr");
        }
        other => panic!("expected MissingStateInPhase, got {other:?}"),
    }
}
