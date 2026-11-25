//! Demand-driven spectrum frames are delivered separately from application events.
use crate::{Failure, SpectrumApi};
pub use pp_audio::SpectrumFrame;
use pp_audio::{SPECTRUM_BANDS, Spectrum};
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct SpectrumState {
    pub analyzer: Spectrum,
    subscription: Mutex<Option<u32>>,
}

impl Drop for SpectrumState {
    fn drop(&mut self) {
        if let Some(id) = self.subscription.get_mut().unwrap() {
            self.analyzer.unsubscribe(*id);
        }
    }
}

impl SpectrumApi<'_> {
    /// Register a consumer, replacing any old subscription. Return false to stop receiving frames.
    /// The callback runs off the UI thread and should return promptly.
    pub fn subscribe(
        &self,
        bands: usize,
        consume: impl FnMut(SpectrumFrame) -> bool + Send + 'static,
    ) -> Result<u32, Failure> {
        if !SPECTRUM_BANDS.contains(&bands) {
            return Err(Failure::new(
                "spectrum",
                "Choose between 48 and 64 spectrum bands.",
            ));
        }
        let state = &self.0.core.spectrum;
        let mut subscription = state.subscription.lock().unwrap();
        let id = state
            .analyzer
            .subscribe(bands, consume)
            .map_err(|_| Failure::new("spectrum", "Could not start spectrum analysis."))?;
        *subscription = Some(id);
        Ok(id)
    }

    pub fn unsubscribe(&self, subscription_id: u32) {
        let state = &self.0.core.spectrum;
        let mut subscription = state.subscription.lock().unwrap();
        if *subscription == Some(subscription_id) {
            state.analyzer.unsubscribe(subscription_id);
            *subscription = None;
        }
    }
}
