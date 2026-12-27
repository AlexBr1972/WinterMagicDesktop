//! Original 32-bar miniature in compound duple time. The final chord carries
//! across the repeat; the sample clock and delay line are never reset.
use super::{Synth, Tone};

// Bass, inner voice, upper voice and colour note, in semitones (A4 = 69).
const VOICINGS: [[u8; 4]; 8] = [
    [38, 57, 66, 76],
    [42, 57, 64, 74],
    [43, 59, 66, 74],
    [47, 54, 62, 69],
    [40, 55, 62, 71],
    [45, 55, 64, 74],
    [49, 57, 64, 71],
    [43, 54, 62, 69],
];
const BARS: [usize; 32] = [
    0, 1, 2, 3, 4, 7, 5, 6, 0, 2, 1, 3, 4, 2, 5, 5, 3, 1, 7, 0, 4, 3, 2, 6, 0, 1, 2, 7, 4, 5, 0, 5,
];

// Phrases use six eighth-note slots per bar. Zero lets the previous note ring.
const PHRASES: [[u8; 12]; 8] = [
    [0, 0, 76, 78, 0, 81, 73, 0, 0, 0, 76, 0],
    [71, 0, 74, 81, 0, 78, 0, 74, 0, 73, 0, 0],
    [76, 0, 0, 79, 78, 0, 74, 0, 0, 0, 71, 74],
    [0, 76, 0, 71, 0, 69, 73, 0, 76, 0, 0, 0],
    [78, 0, 83, 0, 81, 0, 76, 0, 78, 73, 0, 0],
    [74, 0, 0, 69, 71, 0, 78, 0, 0, 76, 0, 74],
    [0, 71, 0, 79, 0, 83, 78, 0, 74, 0, 0, 69],
    [71, 0, 78, 74, 0, 0, 0, 76, 0, 73, 0, 0],
];

impl Synth {
    pub(super) fn play_step(&mut self, step: u64) {
        let bar = (step / 6 % 32) as usize;
        let beat = (step % 6) as usize;
        let part = bar / 8;
        let chord = VOICINGS[BARS[bar]];
        let gain = self.music * (self.frame as f32 / (super::RATE as f32 * 2.5) + 0.28).min(1.);
        if beat == 0 {
            self.note(Tone::Strings, chord[0], 0., 0.145 * gain, 0.);
            self.note(Tone::Strings, chord[2], 0.035, 0.048 * gain, 0.32);
            self.note(Tone::Felt, chord[0] + 12, 0., 0.099 * gain, -0.27);
        }
        if matches!(beat, 1 | 3 | 4) && !(part == 3 && beat == 4) {
            let key = chord[match beat {
                1 => 1,
                3 => 2,
                _ => 3,
            }];
            self.note(
                Tone::Felt,
                key,
                0.014,
                0.064 * gain,
                if beat == 3 { 0.33 } else { -0.37 },
            );
        }
        let phrase = [0, 1, 2, 3, 0, 1, 2, 7, 4, 5, 6, 7, 0, 1, 6, 3][bar / 2];
        let key = PHRASES[phrase][(step % 12) as usize];
        if key != 0 {
            let volume = if beat % 3 == 0 { 0.126 } else { 0.093 };
            self.note(Tone::Glass, key, 0., gain * volume, 0.09);
            if part == 1 || part == 2 && beat == 0 {
                self.note(Tone::Felt, key - 12, 0.03, 0.07 * gain, -0.14);
            }
        }
        if part == 2 && beat == 5 && bar.is_multiple_of(2) {
            self.note(Tone::Glass, chord[3] + 12, 0.12, 0.035 * gain, 0.61);
        }
    }
}
