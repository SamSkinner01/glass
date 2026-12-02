//! The OS layer bites even when the runtime layer is bypassed (ADR-067).
//!
//! The harness is our own (`harness = false`): libtest would run each scenario on a second
//! thread, and lockdown is meant to run before any thread starts.

#[cfg(target_os = "linux")]
mod linux;

fn main() {
    #[cfg(target_os = "linux")]
    linux::main();
    #[cfg(not(target_os = "linux"))]
    println!("\nrunning 0 tests (the OS sandbox is only enforced on Linux)\n");
}
