#![no_main]

use libfuzzer_sys::fuzz_target;
use lytkit_archive::yaz0;

fuzz_target!(|data: &[u8]| {
    if let Ok(raw) = yaz0::decode_with_limit(data, 8 << 20) {
        let packed = yaz0::encode(&raw).expect("decoded data encodes");
        assert_eq!(yaz0::decode(&packed).expect("encoded data decodes"), raw);
    }
    let packed = yaz0::encode(data).expect("any input encodes");
    assert_eq!(yaz0::decode(&packed).expect("encoded data decodes"), data);
});
