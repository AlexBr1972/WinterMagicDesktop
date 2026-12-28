//! Read-only playback signals. Neither metadata nor app identities are queried.
use std::{
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Media::{
        Control::{
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        MediaPlaybackType as Kind,
    },
    Win32::System::{Power::*, WinRT::*},
    core::Result,
};

fn needs_display(flags: u32) -> bool {
    flags & ES_DISPLAY_REQUIRED.0 != 0
}

pub(super) fn display_required() -> bool {
    let mut flags = 0u32;
    // SAFETY: SystemExecutionState is a query with no input and one ULONG output.
    let status = unsafe {
        CallNtPowerInformation(
            SystemExecutionState,
            None,
            0,
            Some(std::ptr::from_mut(&mut flags).cast()),
            size_of::<u32>() as u32,
        )
    };
    status.is_ok() && needs_display(flags)
}

fn playing_video(status: Status, kind: Option<Kind>) -> bool {
    status == Status::Playing && kind == Some(Kind::Video)
}

fn video(manager: &Manager) -> Result<bool> {
    // Check all sessions: a paused player may still own the media keys. A
    // session can disappear at any point; keep checking the remaining ones.
    let sessions = manager.GetSessions()?;
    for i in 0..sessions.Size()? {
        let Ok(info) = sessions.GetAt(i).and_then(|s| s.GetPlaybackInfo()) else {
            continue;
        };
        let Ok(status) = info.PlaybackStatus() else {
            continue;
        };
        let kind = info.PlaybackType().and_then(|value| value.Value()).ok();
        if playing_video(status, kind) {
            return Ok(true);
        }
    }
    Ok(false)
}

// RequestAsync and the media service can block. Keep WinRT on one MTA thread,
// never queue more than one pending sample and never wait in the settings UI.
struct Worker {
    request: SyncSender<()>,
    results: Receiver<Option<bool>>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (request, ticks) = mpsc::sync_channel(1);
        let (output, results) = mpsc::channel();
        thread::Builder::new()
            .name("Video status".into())
            .spawn(move || {
                // SAFETY: This thread owns the apartment and all its media objects.
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                    return;
                }
                {
                    let mut manager = None;
                    let mut retry_after = Instant::now();
                    while ticks.recv().is_ok() {
                        if manager.is_none() && Instant::now() >= retry_after {
                            manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
                            retry_after = Instant::now() + Duration::from_secs(30);
                        }
                        let playing = manager.as_ref().and_then(|m| video(m).ok());
                        if playing.is_none() {
                            manager = None;
                        }
                        // If unavailable, the power and full-screen checks still work.
                        if output.send(playing).is_err() {
                            break;
                        }
                    }
                }
                // SAFETY: Balanced on this thread after releasing every media object.
                unsafe { RoUninitialize() };
            })
            .ok()?;
        Some(Self { request, results })
    }
}

#[derive(Default)]
pub(super) struct Monitor {
    worker: Option<Worker>,
    last_video: Option<Instant>,
}

impl Monitor {
    pub(super) fn playing(&mut self) -> bool {
        if self.worker.is_none() {
            self.worker = Worker::start();
        }
        let Some(worker) = &self.worker else {
            return false;
        };
        for playing in worker.results.try_iter().flatten() {
            self.last_video = playing.then(Instant::now);
        }
        let _ = worker.request.try_send(());
        // A hung service must not disable the timer indefinitely.
        self.last_video
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
    }
}

// Called only in the automatic child, just before showing its first frame.
// Catch a new video even if the panel's previous sample preceded playback.
pub(super) fn video_now() -> bool {
    let Some(worker) = Worker::start() else {
        return false;
    };
    let _ = worker.request.try_send(());
    worker
        .results
        .recv_timeout(Duration::from_millis(500))
        .ok()
        .flatten()
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_display_requests_and_playing_video_count() {
        assert!(!needs_display(0));
        assert!(!needs_display(ES_SYSTEM_REQUIRED.0));
        assert!(needs_display(ES_DISPLAY_REQUIRED.0));
        assert!(needs_display(ES_SYSTEM_REQUIRED.0 | ES_DISPLAY_REQUIRED.0));
        for status in [
            Status::Paused,
            Status::Stopped,
            Status::Closed,
            Status::Changing,
        ] {
            assert!(!playing_video(status, Some(Kind::Video)));
        }
        for kind in [
            None,
            Some(Kind::Unknown),
            Some(Kind::Music),
            Some(Kind::Image),
        ] {
            assert!(!playing_video(Status::Playing, kind));
        }
        assert!(playing_video(Status::Playing, Some(Kind::Video)));
    }

    #[test]
    fn panel_handles_pause_and_temporary_loss_of_the_media_service() {
        let (request, _ticks) = mpsc::sync_channel(1);
        let (send, results) = mpsc::channel();
        let mut monitor = Monitor {
            worker: Some(Worker { request, results }),
            last_video: None,
        };
        assert!(!monitor.playing());
        send.send(Some(true)).unwrap();
        assert!(monitor.playing());
        send.send(None).unwrap();
        assert!(monitor.playing());
        send.send(Some(false)).unwrap();
        assert!(!monitor.playing());
        monitor.last_video = Some(Instant::now() - Duration::from_secs(6));
        assert!(!monitor.playing());
    }

    #[test]
    #[ignore = "queries playback state in the interactive Windows session"]
    fn query_playback_without_metadata() {
        for _ in 0..2 {
            let worker = Worker::start().unwrap();
            worker.request.send(()).unwrap();
            let playing = worker.results.recv_timeout(Duration::from_secs(5)).unwrap();
            println!(
                "display required: {}; video playing: {playing:?}",
                display_required()
            );
            drop(worker.request);
            assert_eq!(
                worker.results.recv_timeout(Duration::from_secs(5)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            );
        }
    }
}
