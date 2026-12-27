use super::*;

fn mock() -> (Player, Receiver<Cue>) {
    let (tx, rx) = mpsc::sync_channel(2);
    let handle = thread::spawn(|| {});
    (
        Player {
            muted: false,
            levels: (40, 55),
            worker: Some(Worker { tx, handle }),
        },
        rx,
    )
}

#[test]
fn toggle_shuts_down_and_gestures_stay_muted() {
    let (mut player, rx) = mock();
    player.play(Cue::Hop);
    assert_eq!(rx.try_recv(), Ok(Cue::Hop));
    player.toggle();
    assert_eq!(rx.try_recv(), Err(TryRecvError::Disconnected));
    assert!(player.muted && player.worker.is_none());
    player.play(Cue::Sparkle);
    assert!(player.worker.is_none());
}

#[test]
fn disconnected_output_leaves_the_scene_silent() {
    let (mut player, rx) = mock();
    drop(rx);
    player.play(Cue::Powder);
    assert!(player.muted && player.worker.is_none());
}
