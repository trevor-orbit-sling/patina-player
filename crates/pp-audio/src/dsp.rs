use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use serde::{Deserialize, Serialize};

pub const MAX_EQ_BANDS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum FilterKind {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqBand {
    pub kind: FilterKind,
    pub frequency_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

impl EqBand {
    fn valid(self) -> bool {
        (1.0..=384_000.0).contains(&self.frequency_hz)
            && (-30.0..=30.0).contains(&self.gain_db)
            && (0.05..=50.0).contains(&self.q)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DspSettings {
    pub preamp_db: f64,
    pub eq: Vec<EqBand>,
    pub clipping_guard: bool,
    /// Stereo attenuation only, from fully left (-1) to fully right (+1).
    pub balance: f32,
}

impl Default for DspSettings {
    fn default() -> Self {
        Self {
            preamp_db: 0.0,
            eq: Vec::new(),
            clipping_guard: true,
            balance: 0.0,
        }
    }
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum DspError {
    #[error("EQ supports at most {MAX_EQ_BANDS} bands")]
    TooManyBands,
    #[error("invalid frequency, gain or Q in EQ band {0}")]
    Band(usize),
    #[error("preamp must be between -60 and +30 dB and balance between -1 and +1")]
    Level,
    #[error("invalid AutoEQ directive on line {0}")]
    AutoEq(usize),
}

impl DspSettings {
    /// Read AutoEQ's Equalizer APO-style ParametricEQ.txt, skipping disabled filters.
    pub fn from_autoeq(text: &str) -> Result<Self, DspError> {
        let mut settings = Self::default();
        for (index, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let bad = || DspError::AutoEq(index + 1);
            let (key, value) = line.split_once(':').ok_or_else(bad)?;
            let parts: Vec<_> = value.split_ascii_whitespace().collect();
            match (
                key.split_ascii_whitespace().collect::<Vec<_>>().as_slice(),
                parts.as_slice(),
            ) {
                (["Preamp"], [db, "dB"]) => {
                    settings.preamp_db = db.parse().map_err(|_| bad())?;
                }
                (["Filter", number], ["OFF", ..]) if number.parse::<u32>().is_ok() => (),
                (["Filter", number], ["ON", kind, "Fc", hz, "Hz", tail @ ..])
                    if number.parse::<u32>().is_ok() =>
                {
                    let kind = match *kind {
                        "PK" => FilterKind::Peaking,
                        "LS" | "LSC" => FilterKind::LowShelf,
                        "HS" | "HSC" => FilterKind::HighShelf,
                        "LP" | "LPQ" => FilterKind::LowPass,
                        "HP" | "HPQ" => FilterKind::HighPass,
                        _ => return Err(bad()),
                    };
                    let (gain, q) = match tail {
                        ["Gain", gain, "dB", "Q", q] => (*gain, q.parse().map_err(|_| bad())?),
                        ["Gain", gain, "dB"] => (*gain, std::f64::consts::FRAC_1_SQRT_2),
                        ["Q", q] if matches!(kind, FilterKind::LowPass | FilterKind::HighPass) => {
                            ("0", q.parse().map_err(|_| bad())?)
                        }
                        [] if matches!(kind, FilterKind::LowPass | FilterKind::HighPass) => {
                            ("0", std::f64::consts::FRAC_1_SQRT_2)
                        }
                        _ => return Err(bad()),
                    };
                    let band = EqBand {
                        kind,
                        frequency_hz: hz.parse().map_err(|_| bad())?,
                        gain_db: gain.parse().map_err(|_| bad())?,
                        q,
                    };
                    if !band.valid() {
                        return Err(bad());
                    }
                    if settings.eq.len() == MAX_EQ_BANDS {
                        return Err(DspError::TooManyBands);
                    }
                    settings.eq.push(band);
                }
                _ => return Err(bad()),
            }
        }
        settings.validate()?;
        Ok(settings)
    }

    pub(crate) fn validate(&self) -> Result<(), DspError> {
        if self.eq.len() > MAX_EQ_BANDS {
            return Err(DspError::TooManyBands);
        }
        if let Some(index) = self.eq.iter().position(|band| !band.valid()) {
            return Err(DspError::Band(index + 1));
        }
        if !(-60.0..=30.0).contains(&self.preamp_db) || !(-1.0..=1.0).contains(&self.balance) {
            return Err(DspError::Level);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Biquad([f64; 5]);

impl Default for Biquad {
    fn default() -> Self {
        Self([1.0, 0.0, 0.0, 0.0, 0.0])
    }
}

impl Biquad {
    fn design(band: EqBand, rate: u32) -> Self {
        let frequency = band.frequency_hz.min(f64::from(rate) * 0.499);
        let (sin, cos) = (std::f64::consts::TAU * frequency / f64::from(rate)).sin_cos();
        let alpha = sin / (2.0 * band.q);
        let a = 10_f64.powf(band.gain_db / 40.0);
        let beta = 2.0 * a.sqrt() * alpha;
        // RBJ biquads, with shelf slope expressed as Q as in Equalizer APO.
        let (b0, b1, b2, a0, a1, a2) = match band.kind {
            FilterKind::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            FilterKind::LowPass => (
                (1.0 - cos) * 0.5,
                1.0 - cos,
                (1.0 - cos) * 0.5,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            FilterKind::HighPass => (
                (1.0 + cos) * 0.5,
                -(1.0 + cos),
                (1.0 + cos) * 0.5,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            FilterKind::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * cos + beta),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - beta),
                (a + 1.0) + (a - 1.0) * cos + beta,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - beta,
            ),
            FilterKind::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * cos + beta),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - beta),
                (a + 1.0) - (a - 1.0) * cos + beta,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - beta,
            ),
        };
        Self([b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0])
    }

    fn magnitude_squared(self, sin: f64, cos: f64) -> f64 {
        let [b0, b1, b2, a1, a2] = self.0;
        // Evaluate both polynomials after rotating by one sample.
        let power = |x, y: f64| x * x + y * y;
        power((b0 + b2) * cos + b1, (b0 - b2) * sin)
            / power((1.0 + a2) * cos + a1, (1.0 - a2) * sin)
    }

    fn process(self, sample: f64, state: &mut [f64; 2]) -> f64 {
        let [b0, b1, b2, a1, a2] = self.0;
        let output = b0 * sample + state[0];
        state[0] = b1 * sample - a1 * output + state[1];
        state[1] = b2 * sample - a2 * output;
        output
    }
}

const SETTINGS_WORDS: usize = MAX_EQ_BANDS * 5 + 4;

#[derive(Clone, Copy)]
pub(crate) struct Prepared {
    filters: [Biquad; MAX_EQ_BANDS],
    len: usize,
    preamp: f64,
    balance: f64,
    guard: bool,
}

impl Prepared {
    pub(crate) fn new(settings: &DspSettings, rate: u32) -> Self {
        let mut filters = [Biquad::default(); MAX_EQ_BANDS];
        for (filter, &band) in filters.iter_mut().zip(&settings.eq) {
            *filter = Biquad::design(band, rate);
        }
        let len = settings.eq.len();
        let mut preamp = 10_f64.powf(settings.preamp_db / 20.0);
        let guard = settings.clipping_guard && (len != 0 || settings.preamp_db != 0.0);
        if guard {
            let nyquist = f64::from(rate) / 2.0;
            // Examine the complete cascade. A logarithmic sweep covers low
            // frequencies; points near each band also cover narrow resonances.
            let hz = (0..=4096)
                .flat_map(|i| {
                    let x = f64::from(i) / 4096.0;
                    [x * nyquist, nyquist * 10_f64.powf((x - 1.0) * 7.0)]
                })
                .chain(settings.eq.iter().flat_map(|band| {
                    let center = band.frequency_hz.min(nyquist * 0.998);
                    (0..=256).map(move |i| center * 2_f64.powf((f64::from(i) - 128.0) / 128.0))
                }));
            let max_power = hz
                .filter(|&f| f <= nyquist)
                .map(|f| {
                    let (sin, cos) = (std::f64::consts::PI * f / nyquist).sin_cos();
                    filters[..len]
                        .iter()
                        .map(|biquad| biquad.magnitude_squared(sin, cos))
                        .product()
                })
                .fold(1.0, f64::max);
            preamp = preamp.min(1.0 / max_power.sqrt());
        }
        Self {
            filters,
            len,
            preamp,
            balance: f64::from(settings.balance),
            guard,
        }
    }

    fn words(self) -> [u64; SETTINGS_WORDS] {
        let mut words = [0; SETTINGS_WORDS];
        words[0] = self.len as u64;
        words[1] = self.preamp.to_bits();
        words[2] = self.balance.to_bits();
        words[3] = u64::from(self.guard);
        for (word, coefficient) in words[4..]
            .iter_mut()
            .zip(self.filters.into_iter().flat_map(|f| f.0))
        {
            *word = coefficient.to_bits();
        }
        words
    }

    fn from_words(words: [u64; SETTINGS_WORDS]) -> Self {
        let mut filters = [Biquad::default(); MAX_EQ_BANDS];
        for (coefficient, word) in filters.iter_mut().flat_map(|f| &mut f.0).zip(&words[4..]) {
            *coefficient = f64::from_bits(*word);
        }
        Self {
            filters,
            len: words[0] as usize,
            preamp: f64::from_bits(words[1]),
            balance: f64::from_bits(words[2]),
            guard: words[3] != 0,
        }
    }
}

/// Single worker writer. The callback attempts one snapshot per buffer and
/// keeps the last complete version if an update is in progress.
pub(crate) struct Parameters {
    version: AtomicU64,
    words: [AtomicU64; SETTINGS_WORDS],
}

impl Parameters {
    pub(crate) fn new(initial: Prepared) -> Self {
        Self {
            version: AtomicU64::new(0),
            words: initial.words().map(AtomicU64::new),
        }
    }

    pub(crate) fn publish(&self, prepared: Prepared) {
        self.version.fetch_add(1, SeqCst);
        for (word, value) in self.words.iter().zip(prepared.words()) {
            word.store(value, SeqCst);
        }
        self.version.fetch_add(1, SeqCst);
    }

    pub(crate) fn read(&self, previous: u64) -> Option<(u64, Prepared)> {
        let version = self.version.load(SeqCst);
        if version == previous || version & 1 != 0 {
            return None;
        }
        let words = std::array::from_fn(|i| self.words[i].load(SeqCst));
        (version == self.version.load(SeqCst)).then(|| (version, Prepared::from_words(words)))
    }
}

pub(crate) struct Dsp {
    pub(crate) version: u64,
    settings: Prepared,
    state: [[[f64; 2]; MAX_EQ_BANDS]; crate::player::MAX_CHANNELS],
}

impl Dsp {
    pub(crate) fn new(settings: Prepared) -> Self {
        Self {
            version: 0,
            settings,
            state: Default::default(),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.state = Default::default();
    }

    pub(crate) fn update(&mut self, parameters: &Parameters) {
        if let Some((version, settings)) = parameters.read(self.version) {
            for states in &mut self.state {
                for (i, state) in states.iter_mut().enumerate().take(settings.len) {
                    if i >= self.settings.len || self.settings.filters[i].0 != settings.filters[i].0
                    {
                        *state = [0.0; 2];
                    }
                }
            }
            self.settings = settings;
            self.version = version;
        }
    }

    pub(crate) fn process(&mut self, pcm: &mut [f32]) {
        let settings = &self.settings;
        if settings.len == 0 && settings.preamp == 1.0 && settings.balance == 0.0 && !settings.guard
        {
            return;
        }
        let stereo = pcm.len() == 2;
        for (channel, sample) in pcm.iter_mut().enumerate() {
            let input = if sample.is_finite() { *sample } else { 0.0 };
            let mut value = f64::from(input) * settings.preamp;
            for (filter, state) in settings.filters[..settings.len]
                .iter()
                .zip(&mut self.state[channel])
            {
                value = filter.process(value, state);
            }
            if stereo {
                let balance = if channel == 0 {
                    settings.balance
                } else {
                    -settings.balance
                };
                value *= 1.0 - balance.max(0.0);
            }
            if settings.guard {
                // The steady-state EQ response cannot bound transient overshoot.
                value = value.clamp(-1.0, 1.0);
            }
            *sample = value as f32;
        }
    }
}
