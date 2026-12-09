//! Trigon on macOS (and any desktop eframe runs on): `cargo run -p trigon`.

fn main() -> eframe::Result {
    trigon::desktop::run()
}
