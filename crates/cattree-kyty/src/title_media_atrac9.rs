// SPDX-License-Identifier: GPL-3.0-or-later
//! RIFF/WAVE demuxing for CatTree's in-process ATRAC9 preview.
use super::{PCM_HZ, PREVIEW_SECONDS};
use atrac9::{Atrac9Config, Decoder};
use std::sync::atomic::{AtomicBool, Ordering};

const ATRAC9_GUID: &[u8; 16] = b"\xd2\x42\xe1\x47\xba\x36\x8d\x4d\x88\xfc\x61\x65\x4f\x8c\x83\x6c";

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?)).ok()
}

struct Stream<'a> {
    cfg: Atrac9Config,
    frames: &'a [u8],
    samples: usize,
    delay: usize,
}

fn parse<'a>(data: &'a [u8], stop: &AtomicBool) -> Option<Stream<'a>> {
    if data.get(..4)? != b"RIFF" || data.get(8..12)? != b"WAVE" {
        return None;
    }
    let end = 8usize.checked_add(u32_at(data, 4)?)?;
    let riff = data.get(12..end)?;
    let (mut fmt, mut fact, mut audio) = (None, None, None);
    let mut remaining = riff;
    // A real title has just a handful of chunks; cap metadata work as well as bytes.
    for _ in 0..4096 {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        if remaining.is_empty() {
            break;
        }
        let size = u32_at(remaining, 4)?;
        let chunk_end = 8usize.checked_add(size)?;
        let chunk = remaining.get(8..chunk_end)?;
        let slot = match remaining.get(..4)? {
            b"fmt " => Some(&mut fmt),
            b"fact" => Some(&mut fact),
            b"data" => Some(&mut audio),
            _ => None,
        };
        if let Some(slot) = slot
            && slot.replace(chunk).is_some()
        {
            return None;
        }
        remaining = remaining.get(chunk_end.checked_add(size % 2)?..)?;
    }
    if !remaining.is_empty() {
        return None;
    }

    let fmt = fmt?;
    let ext = u16_at(fmt, 16)? as usize;
    if u16_at(fmt, 0)? != 0xfffe
        || ext < 34
        || ext > fmt.len().saturating_sub(18)
        || fmt.get(24..40)? != ATRAC9_GUID
    {
        return None;
    }
    let cfg = Atrac9Config::parse(fmt.get(44..48)?.try_into().ok()?).ok()?;
    // The existing SDL preview consumes 48 kHz stereo. Duplicate mono;
    // let FFmpeg handle multichannel mixing or other sample rates.
    if cfg.sample_rate() != PCM_HZ as usize
        || cfg.sample_rate() != u32_at(fmt, 4)?
        || !matches!(cfg.channel_count(), 1 | 2)
        || cfg.channel_count() != u16_at(fmt, 2)? as usize
        || cfg.superframe_bytes() != u16_at(fmt, 12)? as usize
    {
        return None;
    }

    let fact = fact?;
    let samples = u32_at(fact, 0)?;
    let delay = u32_at(fact, 8)?;
    let frames = audio?;
    let packet = cfg.superframe_bytes();
    let available = (frames.len() / packet).checked_mul(cfg.superframe_samples())?;
    if samples == 0 || frames.len() % packet != 0 || samples.checked_add(delay)? > available {
        return None;
    }
    Some(Stream {
        cfg,
        frames,
        samples,
        delay,
    })
}

pub(super) fn decode(data: &[u8], stop: &AtomicBool) -> Option<Vec<u8>> {
    let Stream {
        cfg,
        frames,
        samples,
        delay,
    } = parse(data, stop)?;
    let limit = samples.min(PREVIEW_SECONDS * PCM_HZ as usize);
    let mut decoder = Decoder::new(cfg);
    decoder.set_gapless(delay, Some(limit));
    let mut buffer = vec![0i16; cfg.superframe_pcm_values()];
    let mut pcm = Vec::with_capacity(limit * 4);
    let start = std::time::Instant::now();
    for packet in frames.chunks_exact(cfg.superframe_bytes()) {
        if stop.load(Ordering::Relaxed) || start.elapsed() >= std::time::Duration::from_secs(4) {
            return None;
        }
        let decoded = decoder.decode_superframe_i16(packet, &mut buffer).ok()?;
        for frame in buffer[..decoded.pcm_values_written].chunks_exact(cfg.channel_count()) {
            pcm.extend_from_slice(&frame[0].to_le_bytes());
            pcm.extend_from_slice(&frame[frame.len() - 1].to_le_bytes());
        }
        if pcm.len() == limit * 4 {
            return Some(pcm);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let mut wav = Vec::from(*b"RIFF\0\0\0\0WAVE");
        let mut fmt = [0u8; 52];
        fmt[0..2].copy_from_slice(&0xfffeu16.to_le_bytes());
        fmt[2..4].copy_from_slice(&2u16.to_le_bytes());
        fmt[4..8].copy_from_slice(&48_000u32.to_le_bytes());
        fmt[12..14].copy_from_slice(&512u16.to_le_bytes());
        fmt[16..18].copy_from_slice(&34u16.to_le_bytes());
        fmt[24..40].copy_from_slice(ATRAC9_GUID);
        fmt[44..48].copy_from_slice(&[0xfe, 0x74, 0x0f, 0xf0]);
        let mut fact = [0u8; 12];
        fact[0..4].copy_from_slice(&100u32.to_le_bytes());
        fact[8..12].copy_from_slice(&256u32.to_le_bytes());
        for (tag, chunk) in [
            (b"JUNK", &[0u8; 1][..]),
            (b"fmt ", &fmt),
            (b"fact", &fact),
            (b"data", &[0u8; 512]),
        ] {
            wav.extend(tag);
            wav.extend((chunk.len() as u32).to_le_bytes());
            wav.extend(chunk);
            if chunk.len() % 2 != 0 {
                wav.push(0);
            }
        }
        let size = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&size.to_le_bytes());
        wav
    }

    #[test]
    fn validates_chunks_and_cancellation() {
        let stop = AtomicBool::new(false);
        let mut wav = fixture();
        let source = parse(&wav, &stop).unwrap();
        assert_eq!(source.cfg.channel_count(), 2);
        assert_eq!(source.frames.len(), 512);
        assert_eq!((source.samples, source.delay), (100, 256));
        assert!(parse(&wav[..wav.len() - 1], &stop).is_none());
        stop.store(true, Ordering::Relaxed);
        assert!(decode(&wav, &stop).is_none());
        stop.store(false, Ordering::Relaxed);
        wav[90..94].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse(&wav, &stop).is_none());
    }

    #[test]
    fn optional_native_sample_matches_reference() {
        let Some(sample) = std::env::var_os("CATTREE_MEDIA_TEST_SAMPLE") else {
            return;
        };
        let data = std::fs::read(sample).unwrap();
        let stop = AtomicBool::new(false);
        let source = parse(&data, &stop).expect("supported ATRAC9 title");
        let started = std::time::Instant::now();
        let pcm = decode(&data, &stop).expect("native PCM");
        let count = source.samples.min(PREVIEW_SECONDS * PCM_HZ as usize);
        assert_eq!(pcm.len(), count * 4);
        assert!(pcm.iter().any(|&b| b != 0));
        eprintln!("decoded {count} stereo frames in {:?}", started.elapsed());
        if let Some(reference) = std::env::var_os("CATTREE_MEDIA_TEST_REFERENCE_PCM") {
            // Gapless 48 kHz stereo S16LE, produced independently and capped at 45 s.
            let reference = std::fs::read(reference).unwrap();
            assert_eq!(pcm.len(), reference.len(), "reference duration differs");
            assert!(pcm == reference, "PCM differs from reference");
        }
    }
}
