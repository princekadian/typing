//! Optional sounds. Nothing is opened until sound is switched on, so a muted application has no
//! audio thread. Playing a sound only queues a message; it never blocks input.

use std::sync::mpsc::{Receiver, Sender, channel};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

const MAX_VOICES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Key,
    Error,
    Done,
}

impl Cue {
    fn seconds(self) -> f32 {
        match self {
            Self::Key => 0.03,
            Self::Error => 0.09,
            Self::Done => 0.45,
        }
    }

    /// The waveform at `t` seconds. `noise` is a random value in -1..=1.
    fn sample(self, t: f32, noise: f32) -> f32 {
        use std::f32::consts::TAU;
        let sine = |hz: f32| (t * hz * TAU).sin();
        match self {
            Self::Key => (noise * 0.35 + sine(1700.0) * 0.25) * (-t * 190.0).exp(),
            Self::Error => (sine(190.0) + sine(380.0) * 0.3) * 0.5 * (-t * 28.0).exp(),
            Self::Done => {
                let (hz, t2) = if t < 0.14 { (660.0, t) } else { (880.0, t - 0.14) };
                sine(hz) * 0.4 * (t2 * 400.0).min(1.0) * (-t2 * 11.0).exp()
            }
        }
    }
}

struct Voice {
    cue: Cue,
    volume: f32,
    t: f32,
}

/// An open output. Dropping it closes the device.
pub struct Audio {
    cues: Sender<(Cue, f32)>,
    _stop: Sender<()>,
}

impl Audio {
    /// Opens the default device on a separate thread. `failed` is called if there is none.
    pub fn open(failed: impl FnOnce(String) + Send + 'static) -> Option<Self> {
        let (cues, queue) = channel();
        let (stop, stopped) = channel::<()>();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || match start(queue) {
                // The stream plays until the other end is dropped.
                Ok(_stream) => {
                    let _ = stopped.recv();
                }
                Err(e) => failed(format!("Sound is unavailable: {e}")),
            })
            .ok()?;
        Some(Self { cues, _stop: stop })
    }

    /// `volume` is 0 to 100.
    pub fn play(&self, cue: Cue, volume: u8) {
        if volume > 0 {
            let _ = self.cues.send((cue, (f32::from(volume) / 100.0).powi(2)));
        }
    }
}

type AudioError = Box<dyn std::error::Error>;

fn start(queue: Receiver<(Cue, f32)>) -> Result<cpal::Stream, AudioError> {
    let device = cpal::default_host().default_output_device().ok_or("no output device")?;
    let config = device.default_output_config()?;
    let stream = match config.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config.into(), queue)?,
        SampleFormat::I16 => build::<i16>(&device, config.into(), queue)?,
        SampleFormat::I32 => build::<i32>(&device, config.into(), queue)?,
        SampleFormat::U16 => build::<u16>(&device, config.into(), queue)?,
        other => return Err(format!("unsupported sample format {other}").into()),
    };
    stream.play()?;
    Ok(stream)
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    queue: Receiver<(Cue, f32)>,
) -> Result<cpal::Stream, AudioError> {
    let channels = usize::from(config.channels).max(1);
    let step = 1.0 / config.sample_rate as f32;
    let mut voices: Vec<Voice> = Vec::with_capacity(MAX_VOICES);
    let mut seed = 0x2545_f491u32;
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            while let Ok((cue, volume)) = queue.try_recv() {
                if voices.len() < MAX_VOICES {
                    voices.push(Voice { cue, volume, t: 0.0 });
                }
            }
            for frame in data.chunks_mut(channels) {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                let mut mix = 0.0;
                for v in &mut voices {
                    mix += v.cue.sample(v.t, noise) * v.volume;
                    v.t += step;
                }
                frame.fill(T::from_sample(mix.clamp(-1.0, 1.0)));
            }
            voices.retain(|v| v.t < v.cue.seconds());
        },
        |e| tracing::warn!("audio: {e}"),
        None,
    )?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cues_are_short_bounded_and_fade_out() {
        for cue in [Cue::Key, Cue::Error, Cue::Done] {
            let n = (cue.seconds() * 48_000.0) as usize;
            let peak =
                (0..n).map(|i| cue.sample(i as f32 / 48_000.0, 1.0).abs()).fold(0.0, f32::max);
            assert!(peak > 0.1 && peak <= 1.0, "{cue:?} {peak}");
            assert!(cue.sample(cue.seconds(), 1.0).abs() < 0.06, "{cue:?} ends with a click");
        }
    }
}
