//! Self-contained stereo synthesizer. All timing uses a sample counter, independent
//! of the render loop, the number of monitors and the Windows output buffer size.
mod score;

use std::f32::consts::TAU;

pub const RATE: u32 = 48_000;
const MAX_VOICES: usize = 48;
const STEP: u64 = 15_360;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    Chime(u32),
    Unwrap,
    Sparkle,
    Hop,
    Switch,
    Powder,
    Throw { seconds: f32 },
}

#[derive(Clone, Copy)]
enum Tone {
    Felt,
    Glass,
    Strings,
    Air,
    Drop,
}

// A damped sinusoid follows a second-order recurrence. Compute the trigonometry
// once per note and use f64 here to keep low notes in tune throughout the decay.
struct Partial {
    current: f64,
    next: f64,
    a: f64,
    b: f64,
}

impl Partial {
    fn new(hz: f32, amplitude: f64, decay: f64) -> Self {
        let step = std::f64::consts::TAU * f64::from(hz) / f64::from(RATE);
        let r = (-decay / f64::from(RATE)).exp();
        Self {
            current: 0.,
            next: amplitude * r * step.sin(),
            a: 2. * r * step.cos(),
            b: r * r,
        }
    }

    fn tick(&mut self) -> f32 {
        let sample = self.current;
        self.current = self.next;
        self.next = self.a * self.current - self.b * sample;
        sample as f32
    }
}

enum Source {
    Chord([Partial; 3]),
    Sweep(f32),
    Noise { state: u32, filtered: f32 },
}

struct Voice {
    delay: u32,
    age: u32,
    duration: u32,
    source: Source,
    attack: f32,
    release: f32,
    gain: [f32; 2],
}

impl Voice {
    fn sample(&mut self) -> f32 {
        if self.delay != 0 {
            self.delay -= 1;
            return 0.;
        }
        let t = self.age as f32 / RATE as f32;
        let tail = (self.duration - self.age) as f32 / RATE as f32;
        self.age += 1;
        let wave = match &mut self.source {
            Source::Chord([a, b, c]) => a.tick() + b.tick() + c.tick(),
            Source::Sweep(radians) => (*radians * t * (1. + t * 2.4)).sin() * (-9. * t).exp(),
            Source::Noise { state, filtered } => {
                *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (*state as i32) as f32 / i32::MAX as f32;
                *filtered += 0.18 * (noise - *filtered);
                *filtered * (-10. * t).exp()
            }
        };
        wave * (t / self.attack).min(1.) * (tail / self.release).min(1.)
    }
}

pub struct Synth {
    frame: u64,
    voices: Vec<Voice>,
    echo: Vec<[f32; 2]>,
    music: f32,
    effects: f32,
}

impl Synth {
    /// Independent percentage controls; zero makes a channel group silent.
    pub fn new(music: u8, effects: u8) -> Self {
        Self {
            frame: 0,
            voices: Vec::with_capacity(MAX_VOICES),
            echo: vec![[0.; 2]; (RATE * 27 / 100) as usize],
            music: music.min(100) as f32 / 100.,
            effects: effects.min(100) as f32 / 100.,
        }
    }

    fn note(&mut self, tone: Tone, key: u8, delay: f32, volume: f32, pan: f32) {
        if volume <= 0. || self.voices.len() >= MAX_VOICES {
            return;
        }
        let hz = 440. * 2f32.powf((key as f32 - 69.) / 12.);
        let partial = |ratio, volume, decay| Partial::new(hz * ratio, volume, decay);
        let (source, seconds, attack, release) = match tone {
            Tone::Strings => (
                Source::Chord([
                    partial(1., 0.5, 0.52),
                    partial(1.003, 0.5, 0.52),
                    partial(2., 0.13, 0.52),
                ]),
                2.72,
                0.36,
                0.65,
            ),
            Tone::Felt => (
                Source::Chord([
                    partial(1., 1., 2.25),
                    partial(2.001, 0.24, 2.25),
                    partial(3.009, 0.07, 2.25),
                ]),
                1.85,
                0.012,
                0.05,
            ),
            Tone::Glass => (
                Source::Chord([
                    partial(1., 1., 2.7),
                    partial(2.01, 0.28, 2.7),
                    partial(4.06, 0.12, 8.7),
                ]),
                1.68,
                0.006,
                0.05,
            ),
            Tone::Drop => (Source::Sweep(TAU * hz), 0.47, 0.009, 0.05),
            Tone::Air => (
                Source::Noise {
                    state: self.frame as u32 ^ 0x7953_4145,
                    filtered: 0.,
                },
                0.47,
                0.018,
                0.05,
            ),
        };
        self.voices.push(Voice {
            delay: (delay * RATE as f32) as u32,
            age: 0,
            duration: (seconds * RATE as f32) as u32,
            source,
            attack,
            release,
            gain: [
                volume * (0.5 - 0.5 * pan).sqrt(),
                volume * (0.5 + 0.5 * pan).sqrt(),
            ],
        });
    }

    pub fn trigger(&mut self, cue: Cue) {
        // Leave room for the accompaniment even under very rapid input.
        if self.effects == 0. || self.voices.len() > MAX_VOICES - 18 {
            return;
        }
        let gain = self.effects;
        match cue {
            Cue::Chime(i) => self.note(
                Tone::Glass,
                [74, 78, 81, 83, 86, 90][(i % 6) as usize],
                0.,
                0.19 * gain,
                0.12,
            ),
            Cue::Unwrap | Cue::Sparkle => {
                let keys: &[u8] = if cue == Cue::Unwrap {
                    &[71, 78, 81, 86]
                } else {
                    &[78, 86, 90, 83, 93, 86]
                };
                for (i, &key) in keys.iter().enumerate() {
                    self.note(
                        Tone::Glass,
                        key,
                        i as f32 * 0.093,
                        0.12 * gain,
                        -0.55 + i as f32 * 0.22,
                    );
                }
            }
            Cue::Hop => self.note(Tone::Drop, 58, 0., 0.21 * gain, 0.),
            Cue::Switch => {
                self.note(Tone::Felt, 81, 0., 0.13 * gain, -0.25);
                self.note(Tone::Glass, 88, 0.085, 0.09 * gain, 0.25);
            }
            Cue::Powder => self.note(Tone::Air, 0, 0., 0.29 * gain, 0.),
            Cue::Throw { seconds } => {
                self.note(Tone::Air, 0, 0., 0.14 * gain, -0.25);
                self.note(Tone::Air, 0, seconds.clamp(0., 6.), 0.37 * gain, 0.25);
            }
        }
    }

    pub fn render(&mut self, frames: &mut [[i16; 2]]) {
        for frame in frames {
            if self.music > 0. && self.frame.is_multiple_of(STEP) {
                self.play_step(self.frame / STEP);
            }
            let mut dry = [0.; 2];
            self.voices.retain_mut(|voice| {
                let sample = voice.sample();
                dry[0] += sample * voice.gain[0];
                dry[1] += sample * voice.gain[1];
                voice.age < voice.duration
            });
            let index = (self.frame % self.echo.len() as u64) as usize;
            let [left, right] = self.echo[index];
            self.echo[index] = [dry[0] + 0.24 * right, dry[1] + 0.24 * left];
            for (out, x) in frame
                .iter_mut()
                .zip([dry[0] + 0.16 * right, dry[1] + 0.16 * left])
            {
                // Smooth limiting also guarantees headroom when several cues coincide.
                *out = (x / (1. + x.abs()) * 28_000.) as i16;
            }
            self.frame += 1;
        }
    }
}
