/*
 * Minimal interface to rpi_ws281x for Rust: integers only, so that the Rust
 * side never mirrors the layout of the C structures.
 * Same settings as pynab (nabd/leds_neopixel.py, Adafruit_NeoPixel).
 */
#include <string.h>
#include "vendor/ws2811.h"

/*
 * A single strip, without lock: the Rust side (OPEN, and &mut self on its
 * only Leds) makes sure these functions are never called concurrently.
 */
static ws2811_t strip;
static int channel_in_use = -1;

int nabz_leds_init(int gpio, int dma, int channel, int count, int brightness)
{
    if (channel < 0 || channel >= RPI_PWM_CHANNELS || channel_in_use >= 0) {
        return -1;
    }
    memset(&strip, 0, sizeof(strip));
    strip.freq = WS2811_TARGET_FREQ;
    strip.dmanum = dma;
    strip.channel[channel].gpionum = gpio;
    strip.channel[channel].count = count;
    strip.channel[channel].invert = 0;
    strip.channel[channel].brightness = (uint8_t)brightness;
    strip.channel[channel].strip_type = WS2811_STRIP_GRB;
    ws2811_return_t result = ws2811_init(&strip);
    if (result == WS2811_SUCCESS) {
        channel_in_use = channel;
    }
    return (int)result;
}

/* color: 0xRRGGBB, as Color(r, g, b) in pynab. */
int nabz_leds_set(int index, unsigned int color)
{
    if (channel_in_use < 0 || index < 0 || index >= strip.channel[channel_in_use].count) {
        return -1;
    }
    strip.channel[channel_in_use].leds[index] = color;
    return 0;
}

int nabz_leds_render(void)
{
    if (channel_in_use < 0) {
        return -1;
    }
    return (int)ws2811_render(&strip);
}

void nabz_leds_fini(void)
{
    if (channel_in_use >= 0) {
        ws2811_fini(&strip);
        channel_in_use = -1;
    }
}
