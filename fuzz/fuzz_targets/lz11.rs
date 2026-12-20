#![no_main]

use libfuzzer_sys::fuzz_target;
use lytkit_archive::lz11;

fuzz_target!(|data: &[u8]| {
    if let Ok(raw) = lz11::decode_with_limit(data, 8 << 20) {
        let packed = lz11::encode(&raw).expect("decoded data encodes");
        assert_eq!(lz11::decode(&packed).expect("encoded data decodes"), raw);
    }
    let packed = lz11::encode(data).expect("any input encodes");
    assert_eq!(lz11::decode(&packed).expect("encoded data decodes"), data);
});
