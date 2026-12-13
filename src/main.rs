// Minimal entry point for v0.001: proves the binary builds and reports
// the version from the single VERSION source. The tray UI and Windows
// audio routing are pending work (see PENDENCIAS.md), not claimed here.

fn main() {
    println!("{} {}", perfect_voice::NAME, perfect_voice::VERSION);
    println!("DSP core ready: high-pass, noise gate, tone EQ, gain, limiter.");
    println!("Windows audio routing (WASAPI + VB-CABLE) is not implemented yet.");
}
