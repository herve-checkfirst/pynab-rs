//! The signature of a sound, in the format of Shazam, for the song
//! recognition (`song_signature` packet, PROTOCOL.md): the peaks of its
//! spectrum, never the sound itself. nabz sends it to the recognition
//! service.
//!
//! Adapted from SongRec 0.6.2 (`src/fingerprinting/algorithm.rs` and
//! `signature_format.rs`, <https://github.com/marin-m/SongRec>), copyright
//! marin-m and the contributors of SongRec, GPL-3.0-or-later, as nabz.
//! Changes: rustfft in place of chfft, the Hann window computed instead of
//! its table (the same values within 1e-5), no panics (the asserts of the
//! original are made impossible by construction or turned into errors),
//! the decoding kept for the tests only.
//!
//! The input is 16 kHz mono PCM. Every 128 samples (8 ms), an FFT of the
//! last 2048 samples gives the power of 1025 bins; the peaks are spread in
//! frequency and in time, and a bin stronger than its neighbours, 46 FFTs
//! back, is a peak, kept if its frequency is between 250 Hz and 5.5 kHz.
//! About a thousand FFTs for 10 s: a few seconds on a Pi Zero W, in a
//! thread of its own (`spawn_blocking`).

use std::f32::consts::TAU;

use base64::Engine;

/// The rate of the samples (Hz): the only one handled.
pub const SAMPLE_RATE: u32 = 16_000;
/// The beginning of the URI of a signature, in the request.
pub const URI_PREFIX: &str = "data:audio/vnd.shazam.sig;base64,";
const FFT_SIZE: usize = 2048;
/// Samples between two FFTs.
const HOP: usize = 128;
/// Bins of an FFT of real samples: 0 to FFT_SIZE / 2.
const BINS: usize = FFT_SIZE / 2 + 1;
/// FFTs kept, in rings (a power of two: the indices wrap with a mask).
const RING: usize = 256;
/// A peak is looked for this many FFTs back (the time spreading needs them).
const DELAY: usize = 46;
const MAGIC1: u32 = 0xcafe_2580;
const MAGIC2: u32 = 0x9411_9c00;
/// The header, before the peaks.
const HEADER: usize = 48;
/// Sample rate id of 16 kHz in the header, shifted left by 27.
const RATE_ID_16K: u32 = 3;
/// Type of the first chunk after the header (its length follows).
const FIRST_CHUNK: u32 = 0x4000_0000;
/// Type of the chunk of the first band; the next bands follow.
const BAND_CHUNK: u32 = 0x6003_0040;

/// The bands of frequencies of the peaks, in their order in the signature.
/// The bands are known by their index in [`Signature::peaks`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    /// 250 to 520 Hz.
    Low,
    /// 520 to 1450 Hz.
    Mid,
    /// 1450 to 3500 Hz.
    High,
    /// 3500 to 5500 Hz.
    Top,
}

impl Band {
    /// The band of a frequency (whole hertz), if it is kept.
    fn of(hertz: i32) -> Option<Band> {
        match hertz {
            250..=519 => Some(Band::Low),
            520..=1449 => Some(Band::Mid),
            1450..=3499 => Some(Band::High),
            3500..=5500 => Some(Band::Top),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Band::Low => 0,
            Band::Mid => 1,
            Band::High => 2,
            Band::Top => 3,
        }
    }
}

/// A peak of the spectrum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peak {
    /// The FFT where it is (one every 128 samples).
    pub pass: u32,
    /// Its magnitude, on a log scale.
    pub magnitude: u16,
    /// Its frequency, in 64ths of a bin (16000 / 2048 / 64 Hz).
    pub bin: u16,
}

/// The signature of a sound: its length and its peaks by band, in time order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Signature {
    /// Samples of the sound (16 kHz).
    pub samples: u32,
    /// The peaks of each band, from [`Band::Low`] to [`Band::Top`].
    pub peaks: [Vec<Peak>; 4],
}

impl Signature {
    /// Length of the sound, in milliseconds (`samplems` of the request).
    pub fn milliseconds(&self) -> u32 {
        let milliseconds = u64::from(self.samples) * 1000 / u64::from(SAMPLE_RATE);
        u32::try_from(milliseconds).unwrap_or(u32::MAX)
    }

    pub fn peak_count(&self) -> usize {
        self.peaks.iter().map(Vec::len).sum()
    }

    /// The binary signature: a header of 48 bytes, then a chunk of peaks
    /// per band (little-endian; CRC-32 of all but the first 8 bytes).
    pub fn encode(&self) -> Vec<u8> {
        let mut peaks_chunks = Vec::new();
        for (band, peaks) in self.peaks.iter().enumerate() {
            if peaks.is_empty() {
                continue;
            }
            let mut chunk = Vec::with_capacity(peaks.len() * 5);
            let mut pass = 0u32;
            for peak in peaks {
                // In time order (the generator makes them so); an earlier
                // one is written with its absolute pass.
                let offset = peak.pass.checked_sub(pass).unwrap_or(u32::MAX);
                if offset >= 255 {
                    chunk.push(0xff);
                    chunk.extend_from_slice(&peak.pass.to_le_bytes());
                    pass = peak.pass;
                }
                chunk.push(u8::try_from(peak.pass - pass).unwrap_or(0));
                chunk.extend_from_slice(&peak.magnitude.to_le_bytes());
                chunk.extend_from_slice(&peak.bin.to_le_bytes());
                pass = peak.pass;
            }
            let band = u32::try_from(band).unwrap_or(0);
            push_u32(&mut peaks_chunks, BAND_CHUNK + band);
            push_u32(&mut peaks_chunks, len_u32(chunk.len()));
            peaks_chunks.extend_from_slice(&chunk);
            peaks_chunks.resize(peaks_chunks.len().next_multiple_of(4), 0);
        }
        // What follows the header: the first chunk (8 bytes), the peaks.
        let size = len_u32(8 + peaks_chunks.len());
        let mut data = Vec::with_capacity(HEADER + 8 + peaks_chunks.len());
        push_u32(&mut data, MAGIC1);
        push_u32(&mut data, 0); // the CRC-32, below
        push_u32(&mut data, size);
        push_u32(&mut data, MAGIC2);
        data.extend_from_slice(&[0; 12]);
        push_u32(&mut data, RATE_ID_16K << 27);
        data.extend_from_slice(&[0; 8]);
        // The samples plus 0.24 s of samples, as Shazam expects.
        push_u32(
            &mut data,
            self.samples.saturating_add(SAMPLE_RATE * 24 / 100),
        );
        push_u32(&mut data, (15 << 19) + 0x40000);
        push_u32(&mut data, FIRST_CHUNK);
        push_u32(&mut data, size);
        data.extend_from_slice(&peaks_chunks);
        let crc = crc32fast::hash(&data[8..]);
        data[4..8].copy_from_slice(&crc.to_le_bytes());
        data
    }

    /// The signature as the request carries it: a `data:` URI in base64.
    pub fn uri(&self) -> String {
        let encoded = base64::engine::general_purpose::STANDARD.encode(self.encode());
        format!("{URI_PREFIX}{encoded}")
    }
}

fn push_u32(data: &mut Vec<u8>, value: u32) {
    data.extend_from_slice(&value.to_le_bytes());
}

/// A length of the signature as its fields hold it (a few kilobytes).
fn len_u32(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

/// The Hann window of 2048 points, without its zeros at both ends (as
/// SongRec's table: numpy's `hanning(2050)[1:-1]`).
fn hann_window() -> Vec<f32> {
    (1..=FFT_SIZE)
        .map(|n| 0.5 - 0.5 * (TAU * n as f32 / (FFT_SIZE + 1) as f32).cos())
        .collect()
}

/// Index `back` places before `index` in a ring (negative: after it).
fn ring_back(index: usize, back: isize) -> usize {
    let index = isize::try_from(index).unwrap_or(0) - back;
    usize::try_from(index.rem_euclid(RING as isize)).unwrap_or(0)
}

/// The magnitude of a power on the log scale of the signature.
fn log_magnitude(power: f32) -> f32 {
    power.ln().max(1.0 / 64.0) * 1477.3 + 6144.0
}

/// The signature of 16 kHz mono samples (those after the last whole 128 are
/// left out).
pub fn generate(samples: &[i16]) -> Signature {
    let window = hann_window();
    let fft = rustfft::FftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
    let mut last_samples = vec![0i16; FFT_SIZE];
    let mut samples_index = 0usize;
    let mut buffer = vec![rustfft::num_complex::Complex32::default(); FFT_SIZE];
    let mut outputs = vec![vec![0f32; BINS]; RING];
    let mut spread = vec![vec![0f32; BINS]; RING];
    let mut index = 0usize;
    let mut signature = Signature {
        samples: len_u32(samples.len()),
        ..Signature::default()
    };
    for (pass, chunk) in samples.chunks_exact(HOP).enumerate() {
        // The FFT of the last 2048 samples, windowed.
        last_samples[samples_index..samples_index + HOP].copy_from_slice(chunk);
        samples_index = (samples_index + HOP) % FFT_SIZE;
        for (position, (value, weight)) in buffer.iter_mut().zip(&window).enumerate() {
            let sample = last_samples[(position + samples_index) % FFT_SIZE];
            *value = rustfft::num_complex::Complex32::new(f32::from(sample) * weight, 0.0);
        }
        fft.process(&mut buffer);
        let output = &mut outputs[index];
        for (power, value) in output.iter_mut().zip(&buffer) {
            *power = (value.norm_sqr() / (1 << 17) as f32).max(1e-10);
        }
        // The peaks spread over two bins up, then over the FFTs 1, 3 and 6
        // back.
        let mut current = output.clone();
        for position in 0..BINS - 2 {
            current[position] = current[position]
                .max(current[position + 1])
                .max(current[position + 2]);
        }
        for back in [1, 3, 6] {
            let former = &mut spread[ring_back(index, back)];
            for (value, &new) in former.iter_mut().zip(&current) {
                *value = value.max(new);
            }
        }
        spread[index] = current;
        index = (index + 1) % RING;
        if pass + 1 >= DELAY {
            let pass = u32::try_from(pass + 1 - DELAY).unwrap_or(u32::MAX);
            find_peaks(&outputs, &spread, index, pass, &mut signature);
        }
    }
    signature
}

/// The peaks of the FFT `DELAY` back from `index` (the next one to be
/// written), against the spread FFTs around it.
fn find_peaks(
    outputs: &[Vec<f32>],
    spread: &[Vec<f32>],
    index: usize,
    pass: u32,
    signature: &mut Signature,
) {
    let fft = &outputs[ring_back(index, 46)];
    let spread_49 = &spread[ring_back(index, 49)];
    // The FFTs before and after it (SongRec's offsets 165 to 249 are -91 to
    // -7 in the ring).
    const OTHERS: [isize; 14] = [
        -53, -45, 165, 172, 179, 186, 193, 200, 214, 221, 228, 235, 242, 249,
    ];
    for bin in 10..=1014 {
        let power = fft[bin];
        if power < 1.0 / 64.0 || power < spread_49[bin - 1] {
            continue;
        }
        // Stronger than its neighbours in frequency…
        let neighbours = [
            bin - 10,
            bin - 7,
            bin - 4,
            bin - 3,
            bin + 1,
            bin + 2,
            bin + 5,
            bin + 8,
        ]
        .iter()
        .fold(0f32, |max, &other| max.max(spread_49[other]));
        if power <= neighbours {
            continue;
        }
        // … and in time.
        let around = OTHERS.iter().fold(neighbours, |max, &other| {
            max.max(spread[ring_back(index, -other)][bin - 1])
        });
        if power <= around {
            continue;
        }
        let magnitude = log_magnitude(power);
        let before = log_magnitude(fft[bin - 1]);
        let after = log_magnitude(fft[bin + 1]);
        // A peak: never below its neighbours, the curvature is not negative
        // (SongRec asserts it); a flat one is at the bin itself.
        let curvature = magnitude * 2.0 - before - after;
        let shift = if curvature > 0.0 {
            (after - before) * 32.0 / curvature
        } else {
            0.0
        };
        // `as` saturates: a shift out of range cannot wrap.
        let corrected = (bin as i32 * 64 + shift as i32).clamp(0, i32::from(u16::MAX));
        let hertz = corrected as f32 * (SAMPLE_RATE as f32 / 2.0 / 1024.0 / 64.0);
        if let Some(band) = Band::of(hertz as i32) {
            signature.peaks[band.index()].push(Peak {
                pass,
                magnitude: magnitude as u16,
                bin: u16::try_from(corrected).unwrap_or(u16::MAX),
            });
        }
    }
}

/// The signature of a binary one (tests: what [`Signature::encode`] wrote
/// reads back the same).
#[cfg(test)]
pub fn decode(data: &[u8]) -> Result<Signature, String> {
    let word = |at: usize| -> Result<u32, String> {
        data.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or_else(|| format!("cut at {at}"))
    };
    if word(0)? != MAGIC1 || word(12)? != MAGIC2 {
        return Err("bad magic".to_owned());
    }
    if word(4)? != crc32fast::hash(&data[8..]) {
        return Err("bad CRC".to_owned());
    }
    if usize::try_from(word(8)?).ok() != Some(data.len() - HEADER) {
        return Err("bad size".to_owned());
    }
    if word(28)? >> 27 != RATE_ID_16K {
        return Err("not 16 kHz".to_owned());
    }
    let mut signature = Signature {
        samples: word(40)? - SAMPLE_RATE * 24 / 100,
        ..Signature::default()
    };
    if word(HEADER)? != FIRST_CHUNK {
        return Err("bad first chunk".to_owned());
    }
    let mut at = HEADER + 8;
    while at < data.len() {
        let band = word(at)?.checked_sub(BAND_CHUNK).ok_or("bad band")?;
        let size = usize::try_from(word(at + 4)?).map_err(|_| "bad size")?;
        let peaks = data.get(at + 8..at + 8 + size).ok_or("cut peaks")?;
        let band = usize::try_from(band).map_err(|_| "bad band")?;
        let list = signature.peaks.get_mut(band).ok_or("bad band")?;
        let mut pass = 0u32;
        let mut rest = peaks;
        while let [offset, tail @ ..] = rest {
            rest = tail;
            if *offset == 0xff {
                let (bytes, tail) = rest.split_first_chunk::<4>().ok_or("cut pass")?;
                pass = u32::from_le_bytes(*bytes);
                rest = tail;
                continue;
            }
            pass += u32::from(*offset);
            let (bytes, tail) = rest.split_first_chunk::<4>().ok_or("cut peak")?;
            list.push(Peak {
                pass,
                magnitude: u16::from_le_bytes([bytes[0], bytes[1]]),
                bin: u16::from_le_bytes([bytes[2], bytes[3]]),
            });
            rest = tail;
        }
        at += 8 + size.next_multiple_of(4);
    }
    Ok(signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test sound, the same on every machine: three tones that change
    /// every 0.4 s over a little noise (16 kHz, `seconds` long).
    pub fn test_sound(seconds: usize) -> Vec<i16> {
        let mut noise = 12345u32;
        (0..seconds * 16_000)
            .map(|n| {
                let step = (n / 6400) as f64;
                let t = n as f64 / 16_000.0;
                let tone = |base: f64, ratio: f64| {
                    let hertz = base * (1.0 + 0.37 * ((step * ratio) % 5.0));
                    (std::f64::consts::TAU * hertz * t).sin()
                };
                noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let hiss = f64::from((noise >> 16) & 0x7fff) / 32768.0 - 0.5;
                let value = 6000.0 * tone(300.0, 1.0)
                    + 4000.0 * tone(900.0, 2.0)
                    + 3000.0 * tone(2200.0, 3.0)
                    + 400.0 * hiss;
                value as i16
            })
            .collect()
    }

    #[test]
    fn window_as_songrec_table() {
        let window = hann_window();
        // The first, middle and last values of SongRec's table.
        for (index, expected) in [(0, 0.000_002_350_8), (1023, 1.0), (2047, 0.000_002_350_8)] {
            assert!((window[index] - expected).abs() < 1e-5, "{index}");
        }
    }

    #[test]
    fn silence_has_no_peaks() {
        let signature = generate(&vec![0; 16_000 * 3]);
        assert_eq!(signature.peak_count(), 0);
        assert_eq!(signature.samples, 48_000);
        assert_eq!(signature.milliseconds(), 3000);
        assert_eq!(decode(&signature.encode()), Ok(signature));
    }

    #[test]
    fn too_short_is_empty() {
        assert_eq!(generate(&[]).peak_count(), 0);
        assert_eq!(generate(&[1000; 100]).samples, 100);
    }

    #[test]
    fn encoded_and_decoded() -> Result<(), String> {
        let signature = generate(&test_sound(4));
        assert!(signature.peak_count() > 50, "{}", signature.peak_count());
        let encoded = signature.encode();
        assert_eq!(decode(&encoded)?, signature);
        // The header of SongRec: magics, size, 16 kHz, samples + 0.24 s.
        assert_eq!(encoded[0..4], [0x80, 0x25, 0xfe, 0xca]);
        assert_eq!(encoded[28..32], [0, 0, 0, 0x18]);
        assert_eq!(
            u32::from_le_bytes([encoded[40], encoded[41], encoded[42], encoded[43]]),
            64_000 + 3840
        );
        let uri = signature.uri();
        assert!(uri.starts_with(URI_PREFIX));
        let mut broken = encoded.clone();
        broken[60] ^= 1;
        assert_eq!(decode(&broken), Err("bad CRC".to_owned()));
        Ok(())
    }

    /// Peaks far apart in time are written with their absolute pass.
    #[test]
    fn far_passes() -> Result<(), String> {
        let peak = |pass| Peak {
            pass,
            magnitude: 7000,
            bin: 3000,
        };
        let signature = Signature {
            samples: 1000,
            peaks: [
                vec![peak(3), peak(300), peak(300), peak(1000)],
                vec![],
                vec![],
                vec![peak(0)],
            ],
        };
        assert_eq!(decode(&signature.encode())?, signature);
        Ok(())
    }

    /// The peaks of SongRec 0.6.2 itself (its algorithm.rs with chfft, run
    /// on `test_sound(6)`): counts by band, and the first peaks of each.
    #[test]
    fn same_peaks_as_songrec() {
        let signature = generate(&test_sound(6));
        let counts: Vec<usize> = signature.peaks.iter().map(Vec::len).collect();
        assert_eq!(counts, SONGREC_COUNTS);
        for (band, expected) in SONGREC_FIRST.iter().enumerate() {
            let found: Vec<(u32, u16, u16)> = signature.peaks[band]
                .iter()
                .take(expected.len())
                .map(|peak| (peak.pass, peak.magnitude, peak.bin))
                .collect();
            // The FFTs differ in their last bits: a magnitude may be off by one.
            assert_eq!(found.len(), expected.len(), "band {band}");
            for (found, expected) in found.iter().zip(expected.iter()) {
                assert_eq!((found.0, found.2), (expected.0, expected.2), "band {band}");
                assert!(
                    found.1.abs_diff(expected.1) <= 1,
                    "band {band}: {found:?} {expected:?}"
                );
            }
        }
    }

    const SONGREC_COUNTS: [usize; 4] = [6, 15, 54, 97];
    const SONGREC_FIRST: [&[(u32, u16, u16)]; 4] = [
        &[
            (16, 32567, 2458),
            (77, 32579, 3367),
            (266, 32567, 2458),
            (338, 32576, 3367),
            (539, 32567, 2458),
            (586, 32582, 3367),
        ],
        &[
            (26, 31603, 7373),
            (142, 32808, 4276),
            (173, 32873, 5185),
            (191, 31623, 10100),
            (223, 32773, 6095),
            (279, 31605, 7373),
        ],
        &[
            (9, 16473, 24098),
            (22, 30523, 18022),
            (56, 17119, 27451),
            (57, 18397, 22924),
            (95, 31291, 12829),
            (107, 19168, 15342),
        ],
        &[
            (8, 15544, 31887),
            (9, 15436, 31691),
            (9, 14353, 41858),
            (9, 14256, 43324),
            (15, 15188, 44913),
            (16, 14805, 42250),
        ],
    ];
}
