use std::{mem, ptr, time::Duration};

use windows::{
    Win32::Media::{
        Audio::{
            CALLBACK_NULL, HWAVEOUT, PlaySoundA, SND_ASYNC, SND_FLAGS, SND_MEMORY, SND_NODEFAULT,
            WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, waveOutClose, waveOutGetPosition,
            waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
        },
        MMSYSERR_NOERROR, MMTIME, TIME_BYTES, TIME_SAMPLES,
    },
    core::{PCSTR, PSTR},
};

const WAV_HEADER_BYTES: usize = 44;
pub(crate) const WARM_UP_MILLISECONDS: usize = 160;
const SAMPLE_RATE: u32 = 48_000;
/// One frame of stereo 16-bit PCM.
const FRAME_BYTES: usize = 4;
const WARM_UP_PCM_BYTES: usize = 48_000 * FRAME_BYTES * WARM_UP_MILLISECONDS / 1_000;
static WARM_UP_PCM: [u8; WARM_UP_PCM_BYTES] = [0; WARM_UP_PCM_BYTES];

/// The whole way into Gaming Mode in one piece, so that nothing can come
/// between its parts and the output counts through it evenly.
fn build_up() -> Vec<u8> {
    [
        &WARM_UP_PCM,
        SoundCue::Countdown.pcm(),
        SoundCue::GamingEnter.pcm(),
    ]
    .concat()
}

/// Makes 16-bit samples quieter. The volume that Windows keeps for the app in
/// its mixer stays as it is.
fn scale(pcm: &mut [u8], percent: u8) {
    if percent >= 100 {
        return;
    }
    // Ears hear steps of the square as even.
    let gain = (f32::from(percent) / 100.).powi(2);
    for sample in pcm.as_chunks_mut::<2>().0 {
        let value = f32::from(i16::from_le_bytes(*sample));
        *sample = ((value * gain).round() as i16).to_le_bytes();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoundCue {
    Countdown,
    GamingEnter,
    GamingLeave,
}

impl SoundCue {
    fn wav(self) -> &'static [u8] {
        match self {
            Self::Countdown => include_bytes!("../assets/countdown.wav"),
            Self::GamingEnter => include_bytes!("../assets/gaming-enter.wav"),
            Self::GamingLeave => include_bytes!("../assets/gaming-leave.wav"),
        }
    }

    fn pcm(self) -> &'static [u8] {
        &self.wav()[WAV_HEADER_BYTES..]
    }
}

struct WaveOutPlayer {
    handle: HWAVEOUT,
    // Windows keeps both addresses until the buffer is returned.
    pending: Option<(Box<WAVEHDR>, Vec<u8>)>,
}

impl WaveOutPlayer {
    fn open(pcm: Vec<u8>) -> Option<Self> {
        let buffer_length = u32::try_from(pcm.len()).ok()?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: 48_000,
            nAvgBytesPerSec: 48_000 * FRAME_BYTES as u32,
            nBlockAlign: FRAME_BYTES as u16,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle = HWAVEOUT::default();

        // SAFETY: `format` and `handle` remain valid for this synchronous call.
        let result = unsafe {
            waveOutOpen(
                Some(&mut handle),
                WAVE_MAPPER,
                ptr::from_ref(&format),
                None,
                None,
                CALLBACK_NULL,
            )
        };
        if result != MMSYSERR_NOERROR {
            return None;
        }
        let mut player = Self {
            handle,
            pending: None,
        };
        let mut header = Box::new(WAVEHDR {
            lpData: PSTR(pcm.as_ptr() as *mut u8),
            dwBufferLength: buffer_length,
            ..Default::default()
        });
        let header_size = mem::size_of::<WAVEHDR>() as u32;

        // SAFETY: the header and the PCM have stable addresses. Windows only
        // reads the PCM.
        if unsafe { waveOutPrepareHeader(handle, header.as_mut(), header_size) } != MMSYSERR_NOERROR
        {
            return None;
        }
        // Drop unprepares the header even when writing fails.
        let (header, _) = player.pending.insert((header, pcm));
        // SAFETY: the prepared header stays alive until reset and unprepare.
        if unsafe { waveOutWrite(handle, header.as_mut(), header_size) } != MMSYSERR_NOERROR {
            return None;
        }
        Some(player)
    }

    /// The sound that has played since the output was last idle.
    fn position(&self) -> Option<Duration> {
        let mut time = MMTIME {
            wType: TIME_SAMPLES,
            ..Default::default()
        };
        // SAFETY: the handle is open and `time` outlives this call.
        let result =
            unsafe { waveOutGetPosition(self.handle, &mut time, mem::size_of::<MMTIME>() as u32) };
        if result != MMSYSERR_NOERROR {
            return None;
        }
        // SAFETY: `wType` names the field that Windows chose to fill.
        let frames = match time.wType {
            TIME_SAMPLES => unsafe { time.u.sample },
            TIME_BYTES => unsafe { time.u.cb / FRAME_BYTES as u32 },
            _ => return None,
        };
        Some(Duration::from_secs(frames.into()) / SAMPLE_RATE)
    }
}

impl Drop for WaveOutPlayer {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of the open handle.
        let _ = unsafe { waveOutReset(self.handle) };
        if let Some(mut pending) = self.pending.take() {
            // SAFETY: the header remains allocated at its original address.
            // Keep it and the PCM alive if the driver fails to release it after reset.
            if unsafe {
                waveOutUnprepareHeader(
                    self.handle,
                    pending.0.as_mut(),
                    mem::size_of::<WAVEHDR>() as u32,
                )
            } != MMSYSERR_NOERROR
            {
                mem::forget(pending);
            }
        }
        // SAFETY: all successfully returned headers were unprepared; this is
        // the sole owner of the wave-output handle.
        let _ = unsafe { waveOutClose(self.handle) };
    }
}

pub(crate) struct SoundPlayer {
    player: Option<WaveOutPlayer>,
    /// The WAVE image that `PlaySoundA` reads until it is stopped.
    fallback: Option<Vec<u8>>,
    /// In percent.
    volume: u8,
}

impl Default for SoundPlayer {
    fn default() -> Self {
        Self {
            player: None,
            fallback: None,
            volume: 100,
        }
    }
}

impl Drop for SoundPlayer {
    fn drop(&mut self) {
        self.silence();
    }
}

impl SoundPlayer {
    /// Resolve WAVE_MAPPER again for each cue. A previous output can keep
    /// accepting writes after the user changes the default device.
    fn start(&mut self, mut pcm: Vec<u8>) -> bool {
        self.silence();
        scale(&mut pcm, self.volume);
        self.player = WaveOutPlayer::open(pcm);
        self.player.is_some()
    }

    pub(crate) fn set_volume(&mut self, percent: u8) {
        self.volume = percent;
    }

    pub(crate) fn prepare_countdown(&mut self) -> bool {
        self.start(build_up())
    }

    /// How much of the prepared countdown has played. Negative time, the warm
    /// up, counts as well.
    pub(crate) fn position(&self) -> Option<Duration> {
        self.player.as_ref()?.position()
    }

    pub(crate) fn silence(&mut self) {
        self.player = None;
        if self.fallback.is_some() {
            // SAFETY: no sound stops the asynchronous playback, so nothing
            // reads the image when it is dropped.
            let _ = unsafe { PlaySoundA(PCSTR::null(), None, SND_FLAGS::default()) };
            self.fallback = None;
        }
    }

    /// The restore action may change outputs again before the leave cue.
    pub(crate) fn warm_up(&mut self) {
        self.start(WARM_UP_PCM.to_vec());
    }

    pub(crate) fn play(&mut self, cue: SoundCue) {
        if self.start(cue.pcm().to_vec()) {
            return;
        }

        let mut wav = cue.wav().to_vec();
        scale(&mut wav[WAV_HEADER_BYTES..], self.volume);
        let wav = self.fallback.insert(wav);
        // SAFETY: fallback SND_MEMORY reads the WAVE image, which stays in
        // place until `silence` stops the asynchronous playback.
        let _ = unsafe {
            PlaySoundA(
                PCSTR::from_raw(wav.as_ptr()),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beat;

    /// The power of 2 ms of a cue, from `ms` on.
    fn power(cue: SoundCue, ms: usize) -> f64 {
        let at = |ms: usize| ms * 48 * FRAME_BYTES;
        cue.pcm()[at(ms)..at(ms + 2)]
            .chunks(2)
            .map(|b| f64::from(i16::from_le_bytes([b[0], b[1]])).powi(2))
            .sum()
    }

    #[test]
    fn the_cues_follow_the_timeline_on_screen() {
        let time = |pcm: &[u8]| Duration::from_secs((pcm.len() / FRAME_BYTES) as u64) / SAMPLE_RATE;
        assert_eq!(time(SoundCue::Countdown.pcm()), beat::COUNTDOWN);
        let warm_up = Duration::from_millis(WARM_UP_MILLISECONDS as u64);
        let drop = time(&build_up()) - time(SoundCue::GamingEnter.pcm());
        assert_eq!(drop, warm_up + beat::COUNTDOWN);
        // Every digit and every hit of the drop starts with a kick.
        for (cue, ms) in [
            (SoundCue::Countdown, 1_000),
            (SoundCue::Countdown, 2_000),
            (SoundCue::GamingEnter, 500),
            (SoundCue::GamingEnter, 1_000),
        ] {
            let before: f64 = (1..=5).map(|i| power(cue, ms - 2 * i)).sum();
            let after: f64 = (1..=5).map(|i| power(cue, ms + 2 * i)).sum();
            assert!(after > 1.5 * before, "{cue:?} at {ms} ms: {before} {after}");
        }
    }

    #[test]
    fn the_volume_scales_samples_but_not_time() {
        let samples = |percent| {
            let mut pcm: Vec<u8> = [0, 1_000, -32_768, 32_767i16]
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect();
            scale(&mut pcm, percent);
            pcm.chunks(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>()
        };
        assert_eq!(samples(100), [0, 1_000, -32_768, 32_767]);
        assert_eq!(samples(50), [0, 250, -8_192, 8_192]);
        assert_eq!(samples(0), [0; 4]);
    }

    #[test]
    fn warm_up_matches_the_click_animation_and_cue_pcm_format() {
        assert_eq!(WARM_UP_PCM.len(), 48_000 * 4 * 160 / 1_000);
        assert!(WARM_UP_PCM.iter().all(|sample| *sample == 0));
        for cue in [
            SoundCue::Countdown,
            SoundCue::GamingEnter,
            SoundCue::GamingLeave,
        ] {
            assert_eq!(&cue.wav()[0..4], b"RIFF");
            assert_eq!(cue.pcm().len(), cue.wav().len() - WAV_HEADER_BYTES);
            assert_eq!(cue.pcm().len() % FRAME_BYTES, 0);
            let channels = u16::from_le_bytes([cue.wav()[22], cue.wav()[23]]);
            assert_eq!(usize::from(channels) * 2, FRAME_BYTES);
        }
    }
}
