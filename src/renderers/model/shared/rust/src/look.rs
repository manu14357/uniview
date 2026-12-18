//! Hands a scene to the viewer while it is still being read.

use std::cell::RefCell;

use js_sys::{Date, Function};
use wasm_bindgen::prelude::*;

use crate::pack::PackedModel;

/// Most files are read before that: they are only shown once.
const FIRST: f64 = 120.0;
/// Milliseconds between two looks.
const PAUSE: f64 = 200.0;

struct Viewer {
    callback: Function,
    /// When it wants the next look.
    next: f64,
}

thread_local! {
    static VIEWER: RefCell<Option<Viewer>> = const { RefCell::new(None) };
}

/// From now on `callback` gets what there is of a scene now and then, each time
/// only what is new. Without one, scenes are only shown whole.
#[wasm_bindgen(js_name = onLook)]
pub fn on_look(callback: Option<Function>) {
    VIEWER.set(callback.map(|callback| Viewer { callback, next: Date::now() + FIRST }));
}

pub fn is_wanted() -> bool {
    VIEWER.with_borrow(Option::is_some)
}

pub fn is_due() -> bool {
    VIEWER.with_borrow(|viewer| viewer.as_ref().is_some_and(|viewer| Date::now() >= viewer.next))
}

pub fn send(model: PackedModel) {
    let callback = VIEWER.with_borrow(|viewer| viewer.as_ref().map(|viewer| viewer.callback.clone()));
    if let Some(callback) = callback {
        // Without this look the next one, or the whole scene, still comes.
        drop(callback.call1(&JsValue::NULL, &model.into()));
    }
    VIEWER.with_borrow_mut(|viewer| viewer.iter_mut().for_each(|viewer| viewer.next = Date::now() + PAUSE));
}
