//! Match ambience declared by a stage. Imported sounds name a bounded set of
//! local events. Sample paths resolve only in the stage's checked file table.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub const LOOPS: &[&str] = &[
    "amb_map_trophyroom_bed_main",
    "amb_map_treehouse_bed_main",
    "amb_map_m011_bed_wind",
    "amb_map_treehouse_emit_treehouse_flag",
    "amb_map_m010_bed_main",
    "amb_map_trophyroom_emit_waterfall",
    "amb_map_shared_bed_wind_cliff",
    "amb_map_m011_emit_gust",
];
pub const CUES: &[&str] = &[
    "sfx_cha_steven_emote_wipegem_sparkle",
    "sfx_cha_c021_thunderclap_hit",
    "sfx_cha_garnet_hit_lightningbolt",
    "sfx_cha_c021_lightning_strike_preliminary_hit",
    "sfx_cha_c021_lightning_strike_bigbolt_hit",
    "amb_map_scoobydoo_emit_lightning",
    "sfx_shared_item_snowball_destroy",
];

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ambience {
    /// Otherwise the base map keeps its own ambient emitters too.
    pub replace: bool,
    pub music_map: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub music: Option<Music>,
    pub layers: Vec<Emitter>,
    pub cues: Vec<Emitter>,
}

/// One unpositioned track. The optional region uses PCM frames, with an
/// exclusive end. The frames before the region play once as an intro.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Music {
    pub sample: String,
    #[serde(default)]
    pub gain: f64,
    #[serde(rename = "loop", default = "loop_by_default")]
    pub looping: bool,
    #[serde(default)]
    pub loop_start: Option<u32>,
    #[serde(default)]
    pub loop_end: Option<u32>,
}

fn loop_by_default() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pulse {
    pub pan: f64,
    pub gap: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Emitter {
    pub event: Option<String>,
    pub sample: Option<String>,
    /// Fixed position in UE centimetres. Without one, follow the listener.
    pub at: Option<[f64; 3]>,
    pub object: Option<String>,
    pub gain: f64,
    pub pan: f64,
    /// Additive coefficients for horizontal travel, height and a slow sine.
    pub gain_curve: [f64; 3],
    pub pan_curve: [f64; 3],
    pub wide: bool,
    /// Trigger a one-shot from simulation feedback, or use a timed sequence.
    pub signal: Option<i32>,
    pub first_tick: Option<u32>,
    pub resume_tick: Option<u32>,
    pub sequence: Vec<Pulse>,
    pub quiet_only: bool,
}

impl Emitter {
    fn check(&self, layer: bool) -> Result<(), &'static str> {
        let allowed = if layer { LOOPS } else { CUES };
        match (self.event.as_deref(), self.sample.as_deref()) {
            (Some(ev), None) if allowed.contains(&ev) => {}
            (Some(_), None) => return Err("unsupported imported event"),
            (None, Some(path)) if path.ends_with(".wav") => {}
            _ => return Err("give one event or one .wav sample"),
        }
        if self.at.is_some_and(|xyz| xyz.iter().any(|a| a.abs() > 1_000_000.)) {
            return Err("invalid world position");
        }
        if self.object.is_some() && self.at.is_none() {
            return Err("a moving emitter needs an initial position (at)");
        }
        if !(-96.0..=0.).contains(&self.gain)
            || self.pan.abs() > 4.
            || self.pan_curve.iter().any(|c| c.abs() > 4.)
            || self.gain_curve.iter().any(|c| c.abs() > 96.)
        {
            return Err("gain must be -96 through 0 dB and pan within -4 through 4");
        }
        if self.at.is_some()
            && (self.pan != 0.
                || self.pan_curve != [0.; 3]
                || self.gain_curve != [0.; 3]
                || self.wide
                || (self.event.is_some() && self.gain != 0.))
        {
            return Err("world emitters use spatial attenuation and only samples allow a fixed gain");
        }
        if self.sample.is_some() && self.wide {
            return Err("wide attenuation requires a wide imported event");
        }
        if layer {
            if self.signal.is_some() || self.first_tick.is_some() || self.quiet_only {
                return Err("a looping layer cannot have a cue trigger");
            }
        } else if self.signal.is_some() == self.first_tick.is_some() {
            return Err("a cue needs either signal or first_tick");
        }
        if self.first_tick.is_none() && (!self.sequence.is_empty() || self.resume_tick.is_some()) {
            return Err("a sequence or resume_tick requires first_tick");
        }
        if self.sequence.len() > 32
            || self.sequence.iter().any(|s| s.gap < 6 || s.pan.abs() > 4. || self.at.is_some() && s.pan != 0.)
        {
            return Err("use up to 32 steps, at least 6 ticks apart, and pan only listener-relative cues");
        }
        Ok(())
    }
}

impl Ambience {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 128 * 1024 {
            return Err("audio: exceeds 128 KiB".into());
        }
        let audio: Self = serde_json::from_slice(bytes).map_err(|e| format!("audio: {e}"))?;
        if audio.layers.len() > 8 || audio.cues.len() > 16 {
            return Err("audio: at most 8 looping layers and 16 cues".into());
        }
        if let Some(m) = &audio.music {
            if audio.music_map.is_some() {
                return Err("audio: choose music or music_map".into());
            }
            if !m.sample.ends_with(".wav") || !(-96.0..=0.).contains(&m.gain) {
                return Err("audio.music: give a .wav sample with gain from -96 through 0 dB".into());
            }
            if !m.looping && (m.loop_start.is_some() || m.loop_end.is_some()) {
                return Err("audio.music: loop points require looping".into());
            }
        }
        if let Some(map) = &audio.music_map
            && !(map.starts_with("mus_map_")
                && (9..=80).contains(&map.len())
                && map.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
        {
            return Err("audio.music_map: expected a mus_map_ name".into());
        }
        for (field, entries) in [("layers", &audio.layers), ("cues", &audio.cues)] {
            for (i, source) in entries.iter().enumerate() {
                source.check(field == "layers").map_err(|e| format!("audio.{field}[{i}]: {e}"))?;
            }
        }
        Ok(audio)
    }

    pub fn sources(&self) -> impl Iterator<Item = &Emitter> {
        self.layers.iter().chain(&self.cues)
    }

    pub fn samples(&self) -> impl Iterator<Item = &str> {
        self.sources().filter_map(|s| s.sample.as_deref()).chain(self.music.iter().map(|m| m.sample.as_str()))
    }

    pub fn objects(&self) -> impl Iterator<Item = &str> {
        self.sources().filter_map(|s| s.object.as_deref())
    }

    pub fn validate_samples(&self, files: &BTreeMap<String, Arc<[u8]>>) -> Result<(), String> {
        // Each reference decodes to its own buffer when loading a match.
        let mut total = 0;
        let mut check = |path: &str, limit: usize| -> Result<usize, String> {
            let bytes = files.get(path).ok_or_else(|| format!("audio: missing {path}"))?;
            if bytes.len() > limit << 20 {
                return Err(format!("audio: {path} exceeds {limit} MiB"));
            }
            total += bytes.len();
            if total > 64 << 20 {
                return Err("audio: sample references exceed 64 MiB".into());
            }
            let (channels, data) =
                pcm(bytes).ok_or_else(|| format!("audio: {path} must be 48 kHz mono or stereo PCM16 WAV"))?;
            Ok(data.len() / (2 * usize::from(channels)))
        };
        for path in self.sources().filter_map(|s| s.sample.as_deref()) {
            check(path, 16)?;
        }
        if let Some(m) = &self.music {
            let frames = check(&m.sample, 64)?;
            let end = m.loop_end.map_or(frames, |n| n as usize);
            if m.loop_start.unwrap_or(0) as usize >= end || end > frames {
                return Err(format!("audio.music: loop must satisfy 0 <= loop_start < loop_end <= {frames} frames"));
            }
        }
        Ok(())
    }
}

/// Return the channel count and interleaved little-endian frames without
/// allocating decoded samples during catalog validation.
pub fn pcm(bytes: &[u8]) -> Option<(u16, &[u8])> {
    let word = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    if bytes.len() > 64 << 20
        || bytes.get(..4)? != b"RIFF"
        || bytes.get(8..12)? != b"WAVE"
        || word(&bytes[4..8]) != bytes.len() - 8
    {
        return None;
    }
    let mut chunks = &bytes[12..];
    let mut channels = None;
    // Bound the walk as well as file size. Skip padded metadata chunks.
    for _ in 0..256 {
        let len = word(chunks.get(4..8)?);
        let end = 8usize.checked_add(len)?;
        let data = chunks.get(8..end)?;
        match &chunks[..4] {
            b"fmt " => {
                let count = u16::from_le_bytes(data.get(2..4)?.try_into().ok()?);
                let stride = count.checked_mul(2)?;
                if channels.is_some()
                    || !matches!(count, 1 | 2)
                    || data.get(..2)? != [1, 0]
                    || word(data.get(4..8)?) != 48_000
                    || word(data.get(8..12)?) != 48_000 * usize::from(stride)
                    || data.get(12..14)? != stride.to_le_bytes()
                    || data.get(14..16)? != [16, 0]
                {
                    return None;
                }
                channels = Some(count);
            }
            b"data" => {
                let count = channels?;
                return (len > 0 && len.is_multiple_of(usize::from(count) * 2)).then_some((count, data));
            }
            _ => {}
        }
        chunks = chunks.get(end.checked_add(len % 2)?..)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_and_timed_audio_reject_unbound_or_unsafe_calls() {
        for bad in [
            r#"{"cues":[{"event":"mix_pause_off","signal":1}]}"#,
            r#"{"layers":[{"event":"amb_map_m011_bed_wind","object":"lift"}]}"#,
            r#"{"cues":[{"sample":"bell.wav","first_tick":12,"sequence":[{"gap":0,"pan":0}]}]}"#,
            r#"{"layers":[{"sample":"bell.wav","gain":42}]}"#,
            r#"{"music":{"sample":"song.wav","gain":1}}"#,
            r#"{"music":{"sample":"song.wav","loop":false,"loop_start":0}}"#,
            r#"{"music":{"sample":"song.wav"},"music_map":"mus_map_lionwatch"}"#,
            r#"{"music":{"sample":"song.mp3"}}"#,
        ] {
            assert!(Ambience::read(bad.as_bytes()).is_err());
        }
        let audio =
            Ambience::read(br#"{"cues":[{"sample":"bell.wav","signal":1,"at":[1,2,3],"object":"lift"}]}"#).unwrap();
        assert_eq!(audio.objects().collect::<Vec<_>>(), ["lift"]);
        assert!(audio.validate_samples(&BTreeMap::new()).is_err());
    }

    #[test]
    fn samples_are_bounded_pcm_frames() {
        let mut wav =
            b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\x00\x77\x01\0\x02\0\x10\0data\x02\0\0\0\x08\x01"
                .to_vec();
        assert_eq!(pcm(&wav), Some((1, &[8, 1][..])));
        let files = BTreeMap::from([("track.wav".into(), Arc::from(wav.as_slice()))]);
        let audio = Ambience::read(br#"{"music":{"sample":"track.wav"}}"#).unwrap();
        assert_eq!(audio.samples().collect::<Vec<_>>(), ["track.wav"]);
        assert!(audio.music.as_ref().unwrap().looping);
        audio.validate_samples(&files).unwrap();
        for bad in [
            br#"{"music":{"sample":"track.wav","loop_start":1}}"#.as_slice(),
            br#"{"music":{"sample":"track.wav","loop_end":2}}"#,
            br#"{"music":{"sample":"track.wav","loop_end":0}}"#,
        ] {
            assert!(Ambience::read(bad).unwrap().validate_samples(&files).is_err());
        }
        for n in 0..wav.len() {
            assert_eq!(pcm(&wav[..n]), None);
        }
        wav[22] = 2;
        assert_eq!(pcm(&wav), None);
    }
}
