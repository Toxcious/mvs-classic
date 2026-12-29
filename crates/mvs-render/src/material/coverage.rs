//! Which cooked base pixel shaders can be left out when drawing scenery depth.
//! An early occluder must cover every sample and replace every colour a hidden surface could have written.

use mvs_material::{Frequency, ShaderCode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Coverage {
    #[default]
    Unknown,
    // Writes all six targets wherever depth changes, but may discard a sample.
    Masked,
    Full,
}

pub(super) fn classify(code: &ShaderCode) -> Coverage {
    if code.frequency != Frequency::Pixel || code.output_mask != 0x3f {
        return Coverage::Unknown;
    }
    let Ok(dx) = code.container() else { return Coverage::Unknown };
    if !dx.chunk(b"OSGN").is_some_and(full_targets) {
        return Coverage::Unknown;
    }
    dx.chunk(b"SHEX").or_else(|| dx.chunk(b"SHDR")).map_or(Coverage::Unknown, program_coverage)
}

// The SM5 output signature must contain just SceneColor and GBuffer A to E. A shader writing
// SV_Depth or SV_Coverage would not necessarily agree with fixed-function rasterization.
fn full_targets(signature: &[u8]) -> bool {
    const TARGETS: usize = 6;
    const STRIDE: usize = 24;
    let Some(header) = signature.get(..8) else { return false };
    if header != [6, 0, 0, 0, 8, 0, 0, 0] {
        return false;
    }
    let Some(entries) = signature.get(8..8 + TARGETS * STRIDE) else { return false };
    entries.as_chunks::<STRIDE>().0.iter().enumerate().all(|(slot, entry)| {
        let word = |at| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
        let name = word(0);
        // Register, component mask and never-written mask.
        word(16) == slot
            && entry[20] == 0xf
            && entry[21] == 0
            && signature.get(name..).is_some_and(|s| s.starts_with(b"SV_Target\0"))
    })
}

// SM5 instruction lengths include the opcode token. A custom-data block carries its length
// in the following token. Unknown layouts take the ordinary path.
fn program_coverage(program: &[u8]) -> Coverage {
    const DISCARD: u32 = 13;
    const CUSTOM_DATA: u32 = 53;
    const DCL_GLOBAL_FLAGS: u32 = 106;
    const FORCE_EARLY_DEPTH_STENCIL: u32 = 1 << 13;
    let mut masked = false;
    let mut early = false;
    let (words, tail) = program.as_chunks::<4>();
    if !tail.is_empty() || words.len() <= 2 || u32::from_le_bytes(words[1]) as usize != words.len() {
        return Coverage::Unknown;
    }
    let mut body = &words[2..];
    while let Some(&first) = body.first() {
        let token = u32::from_le_bytes(first);
        let opcode = token & 0x7ff;
        masked |= opcode == DISCARD;
        early |= opcode == DCL_GLOBAL_FLAGS && token & FORCE_EARLY_DEPTH_STENCIL != 0;
        let len = match opcode {
            CUSTOM_DATA => {
                let Some(&size) = body.get(1) else { return Coverage::Unknown };
                let n = u32::from_le_bytes(size);
                if n < 2 {
                    return Coverage::Unknown;
                }
                n
            }
            _ => (token >> 24) & 0x7f,
        };
        if len == 0 || len as usize > body.len() || (opcode == DCL_GLOBAL_FLAGS && len != 1) {
            return Coverage::Unknown;
        }
        body = &body[len as usize..];
    }
    // With forced early tests a discarded pixel can still hide a later occluder
    // without replacing the colours left by an earlier draw.
    match (masked, early) {
        (false, _) => Coverage::Full,
        (true, false) => Coverage::Masked,
        (true, true) => Coverage::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_base_signature_can_occlude() {
        let mut sig = vec![6, 0, 0, 0, 8, 0, 0, 0];
        for i in 0..6 {
            for word in [152u32, i, 0, 3, i, 15] {
                sig.extend(word.to_le_bytes());
            }
        }
        sig.extend(b"SV_Target\0");
        assert!(full_targets(&sig));
        for (offset, bad) in [(0, 7), (8, 255), (24, 1), (28, 7), (29, 1), (155, b'D')] {
            let mut other = sig.clone();
            other[offset] = bad;
            assert!(!full_targets(&other));
        }
        assert!(!full_targets(&sig[..140]));
    }

    #[test]
    fn distinguish_masked_writers_from_forced_early_discard() {
        let classify = |tokens: &[u32]| {
            let bytes: Vec<_> =
                [0x50, 2 + tokens.len() as u32].iter().chain(tokens).flat_map(|t| t.to_le_bytes()).collect();
            program_coverage(&bytes)
        };
        let ret = 1 << 24 | 62;
        let discard = 2 << 24 | 13;
        let force_early = 1 << 24 | 1 << 13 | 106;
        assert_eq!(classify(&[53, 3, discard, ret]), Coverage::Full);
        assert_eq!(classify(&[53, 3, 0, discard, 0, ret]), Coverage::Masked);
        assert_eq!(classify(&[force_early, discard, 0, ret]), Coverage::Unknown);
        assert_eq!(classify(&[force_early | 1 << 11, discard, 0, ret]), Coverage::Unknown);
        assert_eq!(classify(&[53, 3, force_early, discard, 0, ret]), Coverage::Masked);
        assert_eq!(classify(&[2 << 24 | 106, 0, ret]), Coverage::Unknown);
        assert_eq!(classify(&[force_early, ret]), Coverage::Full);
        for bad in [&[53][..], &[53, 1], &[53, 9], &[0], &[2 << 24]] {
            assert_eq!(classify(bad), Coverage::Unknown);
        }
    }
}
