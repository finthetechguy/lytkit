#![no_main]

use libfuzzer_sys::fuzz_target;
use lytkit_format::Texture;

fuzz_target!(|data: &[u8]| {
    let Ok(file) = Texture::read(data) else {
        return;
    };
    let bytes = file.write().expect("a read file writes");
    let again = Texture::read(&bytes).expect("a written file reads");
    assert_eq!(again.write().expect("writes again"), bytes);
});
