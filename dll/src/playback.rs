//! Decides which moment of the simulation the picture shows.
//!
//! A step of the simulation covers the time that has passed since the step before it began.
//! So every simulated moment belongs to a real one, and the picture plays them back in the same
//! rhythm, a little later: like a video that is loaded a little ahead. When the player changes
//! the speed of the game, people change theirs at exactly the right moment, without waiting and
//! without a jump.
//!
//! The delay follows the longest wait for a step in the last seconds. It changes so slowly that
//! nobody sees it.

const STEPS: usize = 32;
/// Shorter delays are not worth it: a few frames, so that a change of speed finds enough of them.
const SHORTEST: f64 = 0.07;

#[derive(Copy, Clone)]
struct Knot {
    real: f64, // when the step began: the step covers the time up to here
    simulated: f64,
}

pub struct Playback {
    clock: f64, // real seconds without pauses and hitches
    frame: f64, // usual length of a frame
    shown: f64, // `clock` in the last frame
    began: u32, // steps ever begun and finished; the first one is the start of the recording
    done: u32,
    longest: f64, // longest wait for a step
    delay: f64,
    knots: [Knot; STEPS],
}

impl Playback {
    pub const fn new() -> Self {
        Playback {
            clock: 0.0,
            frame: 0.016,
            shown: 0.0,
            began: 0,
            done: 0,
            longest: 0.0,
            delay: 0.0,
            knots: [Knot { real: 0.0, simulated: 0.0 }; STEPS],
        }
    }

    /// Starts again at a simulated moment that is calculated and shown.
    pub fn restart(&mut self, simulated: f64) {
        self.knots[0] = Knot { real: self.clock, simulated };
        self.began = 1;
        self.done = 1;
        self.shown = self.clock;
        self.longest = 0.0;
        self.delay = 0.0;
    }

    /// Real time passes. A hitch counts as a slow frame: nobody walks in slow motion after it.
    pub fn pass(&mut self, seconds: f64) {
        self.clock += seconds.clamp(0.0, self.frame * 3.0 + 0.01);
    }

    /// A step begins that simulates everything up to this moment.
    pub fn begin(&mut self, simulated: f64) {
        self.began = self.done + 1;
        self.knots[self.done as usize % STEPS] = Knot { real: self.clock, simulated };
    }

    /// The step is finished.
    pub fn finish(&mut self) {
        self.done = self.began;
    }

    fn finished(&self) -> Knot {
        self.knots[(self.done as usize - 1) % STEPS]
    }

    pub fn delay(&self) -> f64 {
        self.delay
    }

    /// The simulated moment for the picture of this frame, and whether it should have been a
    /// later one that is not calculated yet.
    pub fn picture(&mut self) -> (f64, bool) {
        let passed = self.clock - self.shown;
        self.shown = self.clock;
        self.frame += (passed - self.frame) * 0.1;
        let finished = self.finished();
        let wait = self.clock - finished.real;
        self.longest = wait.max(self.longest * (1.0 - 0.1 * passed.min(1.0)));
        let wanted = (self.longest * 1.05 + 0.003).max(SHORTEST);
        let change = wanted - self.delay;
        self.delay += if change > 0.0 {
            (change * 6.0 * passed).min(0.3 * passed)
        } else {
            (change * passed).max(-0.08 * passed)
        };
        let late = wait > self.delay;
        if late {
            self.delay = wait;
        }
        (self.simulated_at(self.clock - self.delay), late)
    }

    fn simulated_at(&self, real: f64) -> f64 {
        let mut after = self.finished();
        if real >= after.real {
            return after.simulated;
        }
        for back in 2..=(self.done as usize).min(STEPS - 1) {
            let before = self.knots[(self.done as usize - back) % STEPS];
            if before.real <= real {
                let part = (real - before.real) / (after.real - before.real).max(1e-9);
                return before.simulated + (after.simulated - before.simulated) * part;
            }
            after = before;
        }
        after.simulated
    }
}
