use native_bridge::integration_binding::{Binding, Message, Owner};
use std::sync::OnceLock;

static RECEIVER: OnceLock<Message> = OnceLock::new();

pub(crate) fn register() {
    if let Ok(receiver) = Message::register(Owner::Srez) {
        let _ = RECEIVER.set(receiver);
    }
}

pub(crate) fn requested() -> Option<bool> {
    native_integration_contracts::runtime::Catalog::current()
        .ok()?
        .read_integration_enabled("native.srez")
        .ok()
}

pub(crate) fn handle(
    msg: u32,
    w: usize,
    l: isize,
    apply: impl FnOnce(bool) -> Option<Binding>,
) -> Option<isize> {
    RECEIVER.get()?.handle(msg, w, l, requested, apply)
}
