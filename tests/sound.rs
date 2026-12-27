use winter_magic_desktop::sound::{Cue, RATE, Synth};

#[test]
fn playback_is_independent_of_block_boundaries() {
    let mut a = Synth::new(40, 55);
    let mut b = Synth::new(40, 55);
    let mut full = vec![[0; 2]; RATE as usize * 3];
    let mut split = full.clone();
    a.trigger(Cue::Sparkle);
    b.trigger(Cue::Sparkle);
    a.render(&mut full);
    for chunk in split.chunks_mut(379) {
        b.render(chunk);
    }
    assert!(full == split);
    assert!(full.iter().any(|frame| frame[0] != frame[1]));
}

#[test]
fn independent_levels_and_effect_tails() {
    let mut samples = vec![[0; 2]; RATE as usize / 2];
    let cues = [
        Cue::Powder,
        Cue::Chime(37),
        Cue::Unwrap,
        Cue::Sparkle,
        Cue::Switch,
        Cue::Hop,
        Cue::Throw { seconds: 0.73 },
    ];
    let mut muted = Synth::new(0, 0);
    for cue in cues {
        muted.trigger(cue);
    }
    muted.render(&mut samples);
    assert!(samples.iter().all(|f| *f == [0, 0]));
    for cue in cues {
        let mut effects = Synth::new(0, 55);
        effects.trigger(cue);
        effects.render(&mut samples);
        assert!(
            samples.iter().flatten().any(|v| v.abs() > 150),
            "silent cue {cue:?}"
        );
    }
    let mut tail = Synth::new(0, 55);
    tail.trigger(Cue::Throw { seconds: 0.73 });
    tail.render(&mut samples);
    tail.render(&mut samples);
    assert!(samples.iter().flatten().any(|v| v.abs() > 1000));
    for _ in 0..9 {
        tail.render(&mut samples);
    }
    assert!(samples.iter().all(|f| *f == [0, 0]));
}

#[test]
fn rapid_input_keeps_headroom_and_music_continues() {
    let mut synth = Synth::new(100, 100);
    let mut block = [[0; 2]; 480];
    for i in 0..300 {
        for _ in 0..12 {
            synth.trigger(Cue::Sparkle);
        }
        synth.render(&mut block);
        assert!(block.iter().flatten().all(|v| v.abs() < 28_000));
        if i > 0 {
            assert!(block.iter().flatten().any(|v| *v != 0));
        }
    }
}

#[test]
fn full_score_crosses_the_repeat_with_no_silent_bar_or_clipping() {
    let mut synth = Synth::new(40, 0);
    let mut samples = vec![[0; 2]; RATE as usize];
    let mut last = 0i32;
    let mut peak = 0;
    let mut change = 0;
    let mut power = 0f64;
    for _ in 0..64 {
        synth.render(&mut samples);
        let mut energy = 0f64;
        for &[left, right] in &samples {
            let value = i32::from(left);
            peak = peak.max(left.abs()).max(right.abs());
            change = change.max((value - last).abs());
            last = value;
            energy += f64::from(left).powi(2) + f64::from(right).powi(2);
        }
        assert!(energy > 1e7);
        power += energy;
    }
    let rms = (power / (64. * 2. * f64::from(RATE))).sqrt();
    println!("Music: peak {peak}, RMS {rms:.1}, max adjacent change {change} (16-bit PCM)");
    assert!((1500..16000).contains(&peak) && change < 1800 && rms > 120.);
}
