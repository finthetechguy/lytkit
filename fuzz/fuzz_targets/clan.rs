#![no_main]

use libfuzzer_sys::fuzz_target;
use lytkit_format::Animation;

fuzz_target!(|data: &[u8]| {
    let Ok(file) = Animation::read(data) else {
        return;
    };
    let bytes = file.write().expect("a read file writes");
    let again = Animation::read(&bytes).expect("a written file reads");
    assert_eq!(again.write().expect("writes again"), bytes);
});
