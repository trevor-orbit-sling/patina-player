#![no_main]
#![forbid(unsafe_code)]
use libfuzzer_sys::fuzz_target;
fuzz_target!(|input: &[u8]| {
    if let Ok(converted) = pp_styles::convert(input) {
        let output =
            pp_styles::export(&converted.style).expect("conversion must produce a valid style");
        assert_eq!(pp_styles::import(&output).unwrap().style, converted.style);
    }
});
