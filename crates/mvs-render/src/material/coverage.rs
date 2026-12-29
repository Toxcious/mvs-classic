//! Which cooked base pixel shaders can be left out when drawing scenery depth.
//! An early occluder must cover every sample and replace every colour a hidden surface could have written.

use mvs_material::{Frequency, ShaderCode};

pub(super) fn covers_mesh(code: &ShaderCode) -> bool {
    if code.frequency != Frequency::Pixel || code.output_mask != 0x3f {
        return false;
    }
    let Ok(dx) = code.container() else { return false };
    dx.chunk(b"OSGN").is_some_and(full_targets)
        && dx.chunk(b"SHEX").or_else(|| dx.chunk(b"SHDR")).is_some_and(no_discard)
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
fn no_discard(program: &[u8]) -> bool {
    const DISCARD: u32 = 13;
    const CUSTOM_DATA: u32 = 53;
    let (words, tail) = program.as_chunks::<4>();
    if !tail.is_empty() || words.len() <= 2 || u32::from_le_bytes(words[1]) as usize != words.len() {
        return false;
    }
    let mut body = &words[2..];
    while let Some(&first) = body.first() {
        let token = u32::from_le_bytes(first);
        let len = match token & 0x7ff {
            DISCARD => return false,
            CUSTOM_DATA => {
                let Some(&size) = body.get(1) else { return false };
                let n = u32::from_le_bytes(size);
                if n < 2 {
                    return false;
                }
                n
            }
            _ => (token >> 24) & 0x7f,
        };
        if len == 0 || len as usize > body.len() {
            return false;
        }
        body = &body[len as usize..];
    }
    true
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
    fn reject_discard_and_broken_instruction_lengths() {
        let accepts = |tokens: &[u32]| {
            let bytes: Vec<_> =
                [0x50, 2 + tokens.len() as u32].iter().chain(tokens).flat_map(|t| t.to_le_bytes()).collect();
            no_discard(&bytes)
        };
        let ret = 1 << 24 | 62;
        let discard = 2 << 24 | 13;
        assert!(accepts(&[53, 3, discard, ret]));
        assert!(!accepts(&[53, 3, 0, discard, 0, ret]));
        for bad in [&[53][..], &[53, 1], &[53, 9], &[0], &[2 << 24]] {
            assert!(!accepts(bad));
        }
    }
}
