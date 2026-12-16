#[cfg(not(target_arch = "wasm32"))]
use soloud::{Handle, Soloud, audio::Wav, prelude::*};
#[cfg(target_arch = "wasm32")]
type Wav = Vec<f32>;
#[cfg(target_arch = "wasm32")]
type SoloudError = std::convert::Infallible;
use std::f32::consts::TAU;

pub enum Cue {
    Select,
    Gate,
    Boost,
    Impact,
    Locked,
    Finish,
}

pub struct Sound {
    #[cfg(not(target_arch = "wasm32"))]
    engine: Soloud,
    #[cfg(not(target_arch = "wasm32"))]
    cues: [Wav; 6],
    #[cfg(not(target_arch = "wasm32"))]
    _wind: Wav,
    #[cfg(not(target_arch = "wasm32"))]
    wind: Handle,
    muted: bool,
    volume: f32,
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn ice_sample(index: usize, data: *const f32, count: usize, rate: f32);
    fn ice_play(index: usize);
    fn ice_volume(level: f32);
    fn ice_wind(level: f32);
}

const RATE: f32 = 22050.;

impl Sound {
    pub fn new() -> Result<Self, SoloudError> {
        let wind = synth(2., |t, noise| noise * (0.7 + 0.25 * (t * TAU).sin()))?;
        let cues = [
            bells(&[659.], 0.08)?,
            bells(&[784., 1175.], 0.18)?,
            synth(0.55, |t, n| {
                (0.18 * (TAU * (180. + 730. * t) * t).sin() + n) * (1. - t / 0.55)
            })?,
            synth(0.3, |t, n| {
                (n + 0.4 * (TAU * 83. * t).sin()) * (-18. * t).exp()
            })?,
            bells(&[294., 196.], 0.15)?,
            bells(&[523., 659., 784., 1047., 1319.], 0.27)?,
        ];
        #[cfg(target_arch = "wasm32")]
        {
            for (i, sample) in cues.iter().chain([&wind]).enumerate() {
                unsafe { ice_sample(i, sample.as_ptr(), sample.len(), RATE) }
            }
            Ok(Self {
                muted: false,
                volume: 1.,
            })
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let engine = Soloud::default()?;
            let mut wind = wind;
            wind.set_looping(true);
            let voice = engine.play_ex(&wind, 0., 0., false, Handle::PRIMARY);
            Ok(Self {
                engine,
                cues,
                _wind: wind,
                wind: voice,
                muted: false,
                volume: 1.,
            })
        }
    }

    pub fn toggle(&mut self) -> bool {
        self.muted = !self.muted;
        self.apply_volume();
        self.muted
    }

    pub fn volume(&mut self, percent: u16) {
        self.volume = percent as f32 / 100.;
        self.muted = false;
        self.apply_volume();
    }

    fn apply_volume(&mut self) {
        let level = if self.muted { 0. } else { self.volume };
        #[cfg(not(target_arch = "wasm32"))]
        self.engine.set_global_volume(level);
        #[cfg(target_arch = "wasm32")]
        unsafe {
            ice_volume(level)
        }
    }

    pub fn play(&self, cue: Cue) {
        #[cfg(not(target_arch = "wasm32"))]
        self.engine.play(&self.cues[cue as usize]);
        #[cfg(target_arch = "wasm32")]
        unsafe {
            ice_play(cue as usize)
        }
    }

    pub fn skate(&self, speed: f32, carve: f32) {
        let level = (speed / 72.).min(1.) * (0.4 + carve * 0.3);
        #[cfg(not(target_arch = "wasm32"))]
        self.engine.fade_volume(self.wind, level, 0.08);
        #[cfg(target_arch = "wasm32")]
        unsafe {
            ice_wind(level)
        }
    }
}

fn bells(notes: &[f32], duration: f32) -> Result<Wav, SoloudError> {
    synth(duration * (notes.len() + 2) as f32, |t, _| {
        notes
            .iter()
            .enumerate()
            .map(|(i, hz)| {
                let age = (t - i as f32 * duration * 0.65).max(0.);
                let phase = TAU * hz * age;
                (phase.sin() + 0.25 * (phase * 2.).sin()) * 0.23 * (-3. * age / duration).exp()
            })
            .sum()
    })
}

fn synth(duration: f32, f: impl Fn(f32, f32) -> f32) -> Result<Wav, SoloudError> {
    let mut seed = 67_u32;
    let mut noise = 0.;
    let data: Vec<_> = (0..(duration * RATE) as usize)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            noise += 0.12 * (seed as f32 / u32::MAX as f32 * 2. - 1. - noise);
            let t = i as f32 / RATE;
            f(t, noise) * (t.min(duration - t) * 250.).min(1.)
        })
        .collect();
    #[cfg(target_arch = "wasm32")]
    {
        Ok(data)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut wav = Wav::default();
        // Mono PCM, copied by SoLoud before the temporary buffer is dropped.
        unsafe { wav.load_raw_wav_ex(&data, RATE, 1, true, false)? };
        Ok(wav)
    }
}
