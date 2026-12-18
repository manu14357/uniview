//! Says in the browser's console why an engine stopped.

use std::sync::Once;

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn error(message: &str);
}

/// A panic ends the engine with no more than "unreachable" otherwise.
#[wasm_bindgen(start)]
pub fn report_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| std::panic::set_hook(Box::new(|info| error(&format!("UniView 3D engine: {info}")))));
}
