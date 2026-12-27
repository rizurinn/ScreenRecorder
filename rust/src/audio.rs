pub const RATE: i32 = 48_000;
pub const CHANNELS: usize = 2;
/// Frames read per turn, about 85 ms. Smaller blocks wake the CPU more often.
pub const BLOCK: usize = 4096;

/// How far the audio may drift from the recording clock before it is corrected.
const TOLERANCE: i64 = RATE as i64 / 5;

/// Mixes mono microphone and stereo internal samples into stereo. Missing samples count as silence.
pub fn mix(mic: &[i16], internal: &[i16], out: &mut [i16]) {
    for (i, sample) in out.iter_mut().enumerate() {
        let m = mic.get(i / CHANNELS).copied().unwrap_or(0);
        *sample = m.saturating_add(internal.get(i).copied().unwrap_or(0));
    }
}

#[derive(Debug, PartialEq)]
pub enum Correction {
    None,
    /// Insert this many frames of silence first.
    Pad(usize),
    /// Leave the block out.
    Drop,
}

/// Keeps the audio track aligned with the video clock, so gaps and clock drift do not add up.
pub fn correction(written_frames: i64, clock_us: i64) -> Correction {
    let behind = clock_us * RATE as i64 / 1_000_000 - written_frames;
    if behind > TOLERANCE {
        Correction::Pad(behind as usize)
    } else if behind < -TOLERANCE {
        Correction::Drop
    } else {
        Correction::None
    }
}

pub fn wav_header(data_len: u64) -> [u8; 44] {
    // shortcut: WAV sizes are 32 bit, so past 4 GB (about 6 hours) the header stops growing. Use RF64 if that matters.
    let data = data_len.min(u32::MAX as u64 - 36) as u32;
    let byte_rate = RATE as u32 * CHANNELS as u32 * 2;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(data + 36).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&(CHANNELS as u16).to_le_bytes());
    h[24..28].copy_from_slice(&(RATE as u32).to_le_bytes());
    h[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    h[32..34].copy_from_slice(&(CHANNELS as u16 * 2).to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_and_saturates() {
        let mut out = [9i16; 6];
        mix(&[100, i16::MAX], &[1, 2, 5, i16::MIN], &mut out);
        assert_eq!(out, [101, 102, i16::MAX, -1, 0, 0]);
        mix(&[], &[], &mut out);
        assert_eq!(out, [0; 6]);
    }

    #[test]
    fn corrects_only_large_drift() {
        assert_eq!(correction(48_000, 1_000_000), Correction::None);
        assert_eq!(correction(48_000, 1_190_000), Correction::None);
        assert_eq!(correction(48_000, 2_000_000), Correction::Pad(48_000));
        assert_eq!(correction(96_000, 1_000_000), Correction::Drop);
    }

    #[test]
    fn wav_header_layout() {
        let h = wav_header(1000);
        assert_eq!(&h[4..8], &1036u32.to_le_bytes());
        assert_eq!(&h[24..28], &48_000u32.to_le_bytes());
        assert_eq!(&h[28..32], &192_000u32.to_le_bytes());
        assert_eq!(&h[40..44], &1000u32.to_le_bytes());
        assert_eq!(&wav_header(u64::MAX)[4..8], &u32::MAX.to_le_bytes());
    }
}
