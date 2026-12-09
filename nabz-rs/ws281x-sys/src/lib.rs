//! LEDs of the Nabaztag: five WS2812 on GPIO 13 (PWM channel 1, DMA 12),
//! driven by the C library rpi_ws281x, as in pynab. Needs root (/dev/mem).
//!
//! Unsafe code (with hci-sys, the only crate allowed it): four calls to the C shim
//! (`shim.c`), which take and return integers. The shim keeps the strip in
//! C statics without any lock: a single `Leds` exists at a time (`OPEN`),
//! and its methods take `&mut self`, so the shim is never called
//! concurrently.

#[cfg(target_arch = "arm")]
mod ffi {
    unsafe extern "C" {
        pub fn nabz_leds_init(
            gpio: i32,
            dma: i32,
            channel: i32,
            count: i32,
            brightness: i32,
        ) -> i32;
        pub fn nabz_leds_set(index: i32, color: u32) -> i32;
        pub fn nabz_leds_render() -> i32;
        pub fn nabz_leds_fini();
    }
}

/// A `Leds` exists (set by `open`, cleared by its drop or a failed init).
#[cfg(target_arch = "arm")]
static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Number of LEDs: nose, left, center, right, bottom.
pub const COUNT: usize = 5;

/// Error code of rpi_ws281x (value of ws2811_return_t).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Error(pub i32);

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "rpi_ws281x error {}", self.0)
    }
}

impl std::error::Error for Error {}

/// The strip; one at a time (`open` refuses a second one).
pub struct Leds(());

impl Leds {
    /// Same settings as pynab: GPIO 13, DMA 12, PWM channel 1, brightness 200.
    /// Error(-1) if a strip is already open.
    pub fn open() -> Result<Leds, Error> {
        #[cfg(target_arch = "arm")]
        {
            use std::sync::atomic::Ordering;
            if OPEN
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return Err(Error(-1));
            }
            // SAFETY: integer arguments; OPEN was false, so no other Leds
            // uses the shim's statics during this call.
            let code = unsafe { ffi::nabz_leds_init(13, 12, 1, COUNT as i32, 200) };
            if code != 0 {
                OPEN.store(false, Ordering::Release);
                return Err(Error(code));
            }
            Ok(Leds(()))
        }
        #[cfg(not(target_arch = "arm"))]
        Err(Error(-1)) // no Raspberry Pi hardware here
    }

    /// Colour of a LED (0-4), as (red, green, blue); shown by `show`.
    pub fn set(&mut self, index: usize, (red, green, blue): (u8, u8, u8)) -> Result<(), Error> {
        if index >= COUNT {
            return Err(Error(-1));
        }
        let color = (u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue);
        #[cfg(target_arch = "arm")]
        {
            // SAFETY: integer arguments; `&mut self` on the only Leds: no
            // concurrent call to the shim, which checks the index.
            let code = unsafe { ffi::nabz_leds_set(index as i32, color) };
            if code != 0 {
                return Err(Error(code));
            }
        }
        let _ = color;
        Ok(())
    }

    /// Sends the colours to the LEDs.
    pub fn show(&mut self) -> Result<(), Error> {
        #[cfg(target_arch = "arm")]
        {
            // SAFETY: no argument; `&mut self` on the only Leds: no
            // concurrent call to the shim, which checks that the strip is open.
            let code = unsafe { ffi::nabz_leds_render() };
            if code != 0 {
                return Err(Error(code));
            }
        }
        Ok(())
    }
}

impl Drop for Leds {
    fn drop(&mut self) {
        #[cfg(target_arch = "arm")]
        {
            // SAFETY: the only Leds goes away: nothing else uses the shim;
            // releases the DMA and the PWM set up by open.
            unsafe {
                ffi::nabz_leds_fini();
            }
            OPEN.store(false, std::sync::atomic::Ordering::Release);
        }
    }
}
