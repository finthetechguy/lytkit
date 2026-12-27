#![no_main]

use libfuzzer_sys::fuzz_target;
use lytkit_archive::{Compression, Sarc, yaz0};

fn assert_same_files(a: &Sarc, b: &Sarc) {
    assert_eq!(a.entries().len(), b.entries().len());
    for (a, b) in a.entries().iter().zip(b.entries()) {
        assert_eq!((a.hash, &a.name, &a.data), (b.hash, &b.name, &b.data));
    }
}

fuzz_target!(|data: &[u8]| {
    let raw = match Compression::detect(data) {
        Compression::Yaz0 => match yaz0::decode_with_limit(data, 8 << 20) {
            Ok(raw) => raw,
            Err(_) => return,
        },
        _ => data.to_vec(),
    };
    let Ok(mut sarc) = Sarc::read(&raw) else {
        return;
    };
    assert_eq!(sarc.write().expect("a read archive writes"), raw);
    // Each file can need up to 16 KiB of padding.
    if sarc.entries().is_empty() || sarc.entries().len() > 256 {
        return;
    }
    let mut first = sarc.entries()[0].data.clone();
    first.push(1);
    sarc.replace(0, first).expect("the first file exists");
    // More files with one hash than the format allows cannot be written.
    let Ok(bytes) = sarc.write() else {
        return;
    };
    let mut again = Sarc::read(&bytes).expect("a written archive reads");
    assert_same_files(&sarc, &again);
    if again.add("fuzz/new.bin", vec![1, 2, 3]).is_ok()
        && let Ok(bytes) = again.write()
    {
        let edited = Sarc::read(&bytes).expect("an edited archive reads");
        assert_same_files(&again, &edited);
    }
});
