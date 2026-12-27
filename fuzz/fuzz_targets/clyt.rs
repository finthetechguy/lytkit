#![no_main]

use libfuzzer_sys::fuzz_target;
use lytkit_format::Layout;

fuzz_target!(|data: &[u8]| {
    let Ok(file) = Layout::read(data) else {
        return;
    };
    let _ = file.cafe_control();
    for node in file.panes() {
        let _ = node.pane.cafe_part();
    }
    let bytes = file.write().expect("a read file writes");
    let again = Layout::read(&bytes).expect("a written file reads");
    assert_eq!(again.write().expect("writes again"), bytes);
});
