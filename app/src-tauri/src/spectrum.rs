use pp_audio::{SPECTRUM_BANDS, Spectrum, SpectrumFrame};
use tauri::{State, ipc::Channel};

use crate::server::Failure;

#[tauri::command]
pub fn spectrum_subscribe(
    spectrum: State<'_, Spectrum>,
    bands: usize,
    stream: Channel<SpectrumFrame>,
) -> Result<u32, Failure> {
    if !SPECTRUM_BANDS.contains(&bands) {
        return Err(Failure::new(
            "spectrum",
            "Choose between 48 and 64 spectrum bands.",
        ));
    }
    spectrum
        .subscribe(bands, move |frame| stream.send(frame).is_ok())
        .map_err(|_| Failure::new("spectrum", "Could not start spectrum analysis."))
}

#[tauri::command]
pub fn spectrum_unsubscribe(spectrum: State<'_, Spectrum>, subscription_id: u32) {
    spectrum.unsubscribe(subscription_id);
}
