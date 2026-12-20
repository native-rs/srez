//! Test sender. Compiled as an example; never packaged with the application.
#[cfg(windows)]
fn main() {
    use native_bridge::integration_binding::{Owner, synchronize};
    use native_integration_contracts::runtime::Catalog;
    let mut args = std::env::args_os().skip(1);
    let command = args.next().expect("persist, or check without writing");
    let path = args.next().expect("exact installed executable");
    let value = match args.next().as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("on") => true,
        Some("off") => false,
        _ => panic!("expected on or off"),
    };
    assert!(args.next().is_none());
    if command == "persist" {
        Catalog::current().and_then(|c| c.set_enabled("native.srez", value)).unwrap();
    } else {
        assert_eq!(command, "check");
    }
    let outcome = synchronize(Owner::Srez, std::path::Path::new(&path), value);
    println!("{outcome:?}");
}

#[cfg(not(windows))]
fn main() {}
