#![no_main]

use libfuzzer_sys::fuzz_target;
use lytkit_archive::{Darc, lz11};

fuzz_target!(|data: &[u8]| {
    let raw;
    let data = if lz11::is_lz11(data) {
        let Ok(out) = lz11::decode_with_limit(data, 8 << 20) else {
            return;
        };
        raw = out;
        &raw[..]
    } else {
        data
    };
    let Ok(mut darc) = Darc::read(data) else {
        return;
    };
    for (path, file) in darc.files() {
        assert_eq!(
            darc.file(&path).map(|f| f.data.len()),
            Some(file.data.len())
        );
    }
    let bytes = darc.write().expect("a read archive writes");
    let again = Darc::read(&bytes).expect("a written archive reads");
    assert_eq!(again.write().expect("writes again"), bytes);
    if darc.add("fuzz/new.bin", vec![1, 2, 3]).is_ok() {
        let edited = Darc::read(&darc.write().expect("an edited archive writes"))
            .expect("an edited archive reads");
        assert_eq!(
            edited.file("fuzz/new.bin").map(|f| &f.data[..]),
            Some(&[1, 2, 3][..])
        );
    }
});
