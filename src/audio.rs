//! One shared-mode Windows output stream per screen saver, independent of the
//! display count. COM interfaces never leave the thread that created them.
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Win32::{Media::Audio::*, System::Com::*},
    core::Result,
};
use winter_magic_desktop::sound::{Cue, RATE, Synth};

pub struct Player {
    muted: bool,
    worker: Option<Worker>,
    levels: (u8, u8),
}

impl Player {
    pub fn new(music: u8, effects: u8) -> Self {
        Self {
            muted: false,
            worker: None,
            levels: (music, effects),
        }
    }

    pub fn toggle(&mut self) {
        if self.worker.is_some() {
            self.muted = true;
            self.stop();
        } else {
            self.muted = false;
            self.start(None);
        }
    }

    pub fn play(&mut self, cue: Cue) {
        if self.muted {
            return;
        }
        if let Some(worker) = &self.worker {
            // Never let a slow output device stall the Windows message loop.
            if let Err(mpsc::TrySendError::Disconnected(_)) = worker.tx.try_send(cue) {
                self.stop();
                self.muted = true;
            }
        } else {
            self.start(Some(cue));
        }
    }

    fn stop(&mut self) {
        if let Some(Worker { tx, handle }) = self.worker.take() {
            drop(tx);
            let _ = handle.join();
        }
    }

    fn start(&mut self, first: Option<Cue>) {
        let levels = self.levels;
        if levels == (0, 0) {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(12);
        let task = thread::Builder::new()
            .name("winter-audio".into())
            .spawn(move || {
                if let Err(e) = with_output(|out| out.stream(rx, first, levels)) {
                    eprintln!("Sound unavailable: {e}");
                }
            });
        match task {
            Ok(handle) => self.worker = Some(Worker { tx, handle }),
            Err(_) => self.muted = true,
        }
    }
}

struct Worker {
    tx: SyncSender<Cue>,
    handle: JoinHandle<()>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;

struct Output {
    client: IAudioClient,
    render: IAudioRenderClient,
    capacity: u32,
}

fn with_output(run: impl FnOnce(Output) -> Result<()>) -> Result<()> {
    // SAFETY: Private audio thread or dedicated diagnostic process. All COM
    // interfaces are released before balancing initialization on this thread.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let result = Output::open().and_then(run);
    // SAFETY: Balanced with the successful initialization above.
    unsafe {
        CoUninitialize();
    }
    result
}

/// Negotiate the actual device format and submit a silent packet. Never call Start.
pub fn check() -> Result<()> {
    with_output(|out| {
        // SAFETY: Just initialized; the entire buffer is available. The SILENT
        // flag tells WASAPI to ignore the returned storage.
        unsafe {
            out.render.GetBuffer(out.capacity)?;
            out.render
                .ReleaseBuffer(out.capacity, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
        }
    })
}

impl Output {
    fn open() -> Result<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
            | AUDCLNT_STREAMFLAGS_NOPERSIST;
        // SAFETY: COM is initialized on this thread, and format describes packed
        // stereo i16 frames. No recording, exclusive access or volume changes.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 600_000, 0, &format, None)?;
            let capacity = client.GetBufferSize()?;
            let render = client.GetService()?;
            Ok(Self {
                client,
                render,
                capacity,
            })
        }
    }

    fn submit(&self, frames: &[[i16; 2]]) -> Result<()> {
        if frames.is_empty() {
            return Ok(());
        }
        let count = frames.len() as u32;
        // SAFETY: The caller limits count to available frames. The device uses
        // four-byte PCM frames. Write only bytes, with no alignment assumption.
        unsafe {
            let dst = self.render.GetBuffer(count)?;
            std::ptr::copy_nonoverlapping(frames.as_ptr().cast::<u8>(), dst, size_of_val(frames));
            self.render.ReleaseBuffer(count, 0)
        }
    }

    fn stream(self, rx: Receiver<Cue>, first: Option<Cue>, levels: (u8, u8)) -> Result<()> {
        let mut synth = Synth::new(levels.0, levels.1);
        if let Some(cue) = first {
            synth.trigger(cue);
        }
        // A user may have muted or exited while the device was opening.
        match rx.try_recv() {
            Err(TryRecvError::Disconnected) => return Ok(()),
            Ok(cue) => synth.trigger(cue),
            Err(TryRecvError::Empty) => {}
        }
        let mut block = vec![[0; 2]; self.capacity as usize];
        synth.render(&mut block);
        self.submit(&block)?;
        // SAFETY: The client is initialized and primed. All subsequent calls
        // are on the same worker and no buffers are held across waits.
        unsafe {
            self.client.Start()?;
        }
        loop {
            let closing = match rx.recv_timeout(Duration::from_millis(9)) {
                Ok(cue) => {
                    synth.trigger(cue);
                    false
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => true,
            };
            // SAFETY: Read-only query on this thread's running stream.
            let queued = unsafe { self.client.GetCurrentPadding()? };
            let free = self.capacity.saturating_sub(queued) as usize;
            if closing {
                // If just primed there may be no writable frames yet. Leave
                // enough room for a short ramp instead of stopping at a peak.
                let count = block.len().min(RATE as usize / 50);
                if free < count {
                    thread::sleep(Duration::from_millis(25));
                }
                // SAFETY: No other client can enqueue frames on our stream.
                let queued = unsafe { self.client.GetCurrentPadding()? };
                let count = count.min(self.capacity.saturating_sub(queued) as usize);
                let fade = &mut block[..count];
                synth.render(fade);
                for (i, frame) in fade.iter_mut().enumerate() {
                    let gain = (count - 1 - i) as f32 / count as f32;
                    for v in frame {
                        *v = (*v as f32 * gain) as i16;
                    }
                }
                self.submit(fade)?;
                thread::sleep(Duration::from_secs_f64(
                    (queued as usize + count) as f64 / RATE as f64,
                ));
                // SAFETY: Final packet drained and all borrowed storage returned.
                return unsafe { self.client.Stop() };
            }
            synth.render(&mut block[..free]);
            self.submit(&block[..free])?;
        }
    }
}
