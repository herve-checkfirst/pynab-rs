//! Compiles rpi_ws281x (vendor/: commit 4b41a83, the one embedded by
//! rpi-ws281x-python 4.3.3 used by pynab) and the shim. ARM Linux only: the
//! library drives the Raspberry Pi hardware (PWM, DMA).

fn main() {
    println!("cargo::rerun-if-changed=shim.c");
    println!("cargo::rerun-if-changed=vendor");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("arm") {
        return;
    }
    cc::Build::new()
        .files([
            "shim.c",
            "vendor/ws2811.c",
            "vendor/pwm.c",
            "vendor/dma.c",
            "vendor/mailbox.c",
            "vendor/rpihw.c",
            "vendor/pcm.c",
        ])
        // Clean with -Wall -Wextra (gcc of rust-musl-cross): shown if not.
        .warnings(true)
        .extra_warnings(true)
        .compile("ws2811");
}
