#![no_main]
#![forbid(unsafe_code)]
use libfuzzer_sys::fuzz_target;
fuzz_target!(|input: &[u8]| {
    if let Ok(import) = pp_styles::import(input) {
        let output = pp_styles::export(&import.style).expect("valid style must export");
        let again = pp_styles::import(&output).expect("export must import");
        assert_eq!(import.style, again.style);
        assert!(again.warnings.is_empty());
    }
});
