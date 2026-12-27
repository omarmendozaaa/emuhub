//! The interface's sounds: three short tones, made here rather than played
//! from files.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{f32::consts::TAU, sync::mpsc, thread, time::Duration};

#[derive(Debug, Clone, Copy)]
pub enum Sound {
    Move,
    Ok,
    Back,
}

impl Sound {
    /// First and last frequency, length in seconds and volume.
    fn tone(self) -> (f32, f32, f32, f32) {
        match self {
            Sound::Move => (1400.0, 1100.0, 0.05, 0.035),
            Sound::Ok => (660.0, 1320.0, 0.16, 0.06),
            Sound::Back => (700.0, 380.0, 0.12, 0.05),
        }
    }

    fn samples(self, rate: f32) -> Vec<f32> {
        let (from, to, len, volume) = self.tone();
        let n = (rate * len) as usize;
        let mut phase = 0.0;
        (0..n)
            .map(|i| {
                let t = i as f32 / n as f32;
                phase += TAU * (from * (to / from).powf(t)) / rate;
                // Starts and ends in silence, so it does not click.
                let envelope = (t * 40.0).min(1.0) * (1.0 - t).powi(2);
                (phase.sin() + 0.25 * (phase * 2.0).sin()) * volume * envelope
            })
            .collect()
    }
}

/// Plays sounds from a thread that holds the audio output only while there
/// is something to play.
pub struct Player(mpsc::Sender<Sound>);

impl Player {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel::<Sound>();
        thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                if let Err(e) = play(first, &rx) {
                    log::debug!("sonido: {e}");
                }
            }
        });
        Self(tx)
    }

    pub fn play(&self, s: Sound) {
        let _ = self.0.send(s);
    }
}

/// Plays until nobody asks for a sound in a while.
fn play(first: Sound, rx: &mpsc::Receiver<Sound>) -> Result<(), Box<dyn std::error::Error>> {
    let device = cpal::default_host().default_output_device().ok_or("sin salida de audio")?;
    let supported = device.default_output_config()?;
    let config: cpal::StreamConfig = supported.config();
    let (rate, channels) = (config.sample_rate as f32, config.channels as usize);
    let (tx, queue) = mpsc::channel::<Vec<f32>>();
    let mut playing: Vec<(Vec<f32>, usize)> = vec![];
    let stream = device.build_output_stream(
        &config,
        move |out: &mut [f32], _: &_| {
            playing.extend(queue.try_iter().map(|s| (s, 0)));
            for frame in out.chunks_mut(channels) {
                let mut v = 0.0;
                for (s, at) in &mut playing {
                    v += s.get(*at).copied().unwrap_or(0.0);
                    *at += 1;
                }
                frame.fill(v);
            }
            playing.retain(|(s, at)| *at < s.len());
        },
        |e| log::debug!("sonido: {e}"),
        None,
    )?;
    stream.play()?;
    tx.send(first.samples(rate))?;
    while let Ok(s) = rx.recv_timeout(Duration::from_secs(4)) {
        tx.send(s.samples(rate))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_are_quiet_and_do_not_click() {
        for s in [Sound::Move, Sound::Ok, Sound::Back] {
            let v = s.samples(48000.0);
            assert!(v.iter().all(|x| x.abs() < 0.1) && v[0].abs() < 0.01 && v[v.len() - 1].abs() < 0.01);
        }
    }
}
