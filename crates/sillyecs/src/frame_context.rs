use crate::WorldId;

/// A frame context.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct FrameContext {
    /// The world ID.
    pub world_id: WorldId,
    /// The frame number.
    pub frame_number: u64,
    /// The time in seconds since the last frame; while a phase runs, since that phase last started.
    pub delta_time_secs: f32,
    /// The step length in seconds of the fixed phase currently running.
    ///
    /// Set to the phase's `SystemPhase::<PHASE>_SECS` by `apply_system_phases` and
    /// `par_apply_system_phases` while they run a fixed phase, and reset to `0.0` afterwards.
    /// Starts at 1/60 s before the first frame. Calling a phase's `apply_system_phase_*` method
    /// directly does not set it.
    pub fixed_time_secs: f32,
    /// The start time of the current frame.
    pub current_frame_start: crate::Instant,
    /// The start time of the last frame.
    pub last_frame_start: crate::Instant,
}

#[allow(dead_code)]
impl FrameContext {
    /// Constructs a new frame context.
    #[doc(hidden)]
    pub fn new(world_id: WorldId) -> Self {
        Self {
            world_id,
            frame_number: 0,
            delta_time_secs: 0.0,
            fixed_time_secs: 1.0 / 60.0,
            current_frame_start: crate::Instant::now(),
            last_frame_start: crate::Instant::now(),
        }
    }

    /// Resets the frame context, e.g. after the application came back to foreground.
    #[doc(hidden)]
    pub fn reset(&mut self) {
        self.current_frame_start = crate::Instant::now();
        self.last_frame_start = crate::Instant::now();
    }
}
