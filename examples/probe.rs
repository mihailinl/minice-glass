//! Print what minice-glass reads from this desktop (read-only): `cargo run --example probe [-- --watch]`.
fn main() {
    let s = minice_glass::System::read();
    println!("{s:#?}");
    let t = s.tokens(true);
    println!("tokens (blur available): source {:?}, bg {}, accent {}, glass {}", t.source, minice_glass::color::to_hex(t.bg), minice_glass::color::to_hex(t.accent), t.glass);
    println!("plan: {:?}, style {:?}, reduced motion {}", minice_glass::HeaderPlan::new(&s.buttons), s.button_style(), s.reduced_motion());
    if std::env::args().any(|a| a == "--watch") {
        minice_glass::system::watch(|s| {
            let t = s.tokens(true);
            println!("changed: source {:?} accent {} buttons {:?}", t.source, minice_glass::color::to_hex(t.accent), s.buttons);
            true
        });
        std::thread::park();
    }
}
