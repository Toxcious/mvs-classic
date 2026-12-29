//! The port's own HLSL in this crate, every (source, entry, target) `lighting::compile` is called with, and the
//! DXBC `D3DCompile` makes of each, committed in `shaders/` (Linux has no `D3DCompile`), with `shaders/keys.txt`
//! naming each blob's `mvs_d3d::dxbc_key`. Windows loads the blobs too (`committed`), so a match's load compiles
//! nothing.

use crate::flood::{FloodStyle, look_source as flood};
use crate::menuscene::holiday;
use crate::post::skip::src;
use crate::weather::WeatherKind;
use crate::{
    blackout, capture, card, decor, hole, ko_zoom, lava, lighting, post, scenery, stage_look, translucency, wheel_fx,
    wind, winter,
};

/// One compiled shader: its blob's name (`<module>.<const>.<entry>.<target>`), the source, entry and target it is
/// compiled with, and the committed blob.
pub(crate) struct Shader {
    pub name: &'static str,
    pub src: String,
    pub entry: &'static str,
    pub target: &'static str,
    pub dxbc: &'static [u8],
}

/// A `Shader` whose name is made of its module, constant, entry and target, and whose blob is that name's file.
macro_rules! shader {
    ($module:ident, $konst:ident, $entry:literal, $target:literal, $src:expr) => {{
        const NAME: &str = concat!(stringify!($module), ".", stringify!($konst), ".", $entry, ".", $target);
        Shader {
            name: NAME,
            src: String::from($src),
            entry: $entry,
            target: $target,
            dxbc: include_bytes!(concat!(
                "../shaders/",
                stringify!($module),
                ".",
                stringify!($konst),
                ".",
                $entry,
                ".",
                $target,
                ".dxbc"
            )),
        }
    }};
}

/// The committed blob of `entry` for `target` made of this very `src`, if one is listed: the blob is this source's
/// only while `keys.txt` holds the source's key under the blob's name (the list's own `src` is the edited source
/// too, so it cannot tell), and a source edited since its blobs were made gets none.
#[cfg(windows)]
pub(crate) fn committed(src: &str, entry: &str, target: &str) -> Option<&'static [u8]> {
    static LIST: std::sync::OnceLock<Vec<Shader>> = std::sync::OnceLock::new();
    let s = LIST.get_or_init(shaders).iter().find(|s| s.entry == entry && s.target == target && s.src == src)?;
    let line = format!("{} {:016x}", s.name, mvs_d3d::dxbc_key(src, entry, target));
    include_str!("../shaders/keys.txt").lines().any(|l| l == line).then_some(s.dxbc)
}

/// The HLSL a weather's look compiles (its outdoor and indoor forms share one text).
fn weather_source(kind: WeatherKind) -> String {
    crate::weather::form(kind, false).expect("a written look").source()
}

pub(crate) const EMITTERS: &str = include_str!("renderer/program/particles.hlsl");
pub(crate) const SCENE: (&str, &str) = ("scene.hlsl", include_str!("look/scene.hlsl"));

pub(crate) fn scene_file() -> crate::look::LookFile {
    serde_json::from_str(include_str!("look/scene.json")).expect("stage effect templates")
}

fn scene_source() -> String {
    crate::look::source(&scene_file(), Some(SCENE))
}

/// Every shader this crate compiles, one entry per `compile` call site.
pub(crate) fn shaders() -> Vec<Shader> {
    use post::pass::SCREEN_POSITION_VS;
    use post::skip::{COPY, DILATE, MARK, REDUCE};
    vec![
        shader!(pbr, SOURCE, "MainVS", "vs_5_0", crate::renderer::pbr::SOURCE),
        shader!(pbr, SOURCE, "MainPS", "ps_5_0", crate::renderer::pbr::SOURCE),
        shader!(stage, EMITTERS, "MainVS", "vs_5_0", EMITTERS),
        shader!(stage, EMITTERS, "MainPS", "ps_5_0", EMITTERS),
        shader!(particles, SURFACE, "MeshVS", "vs_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "StripVS", "vs_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "SpriteVS", "vs_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "ScrollPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "TrailPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "TilesPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "TintPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "SweepPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "DoubleSweepPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "EdgePS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "SmokePS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "StreakPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "FogPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "BurstPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "WispyPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "ShadowPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "FlamePS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "OverlayVS", "vs_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "RgbaPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "ContactPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "ArcPS", "ps_5_0", crate::particles::SURFACE),
        shader!(particles, SURFACE, "SpikePS", "ps_5_0", crate::particles::SURFACE),
        shader!(lighting, SOURCE, "MainVS", "vs_5_0", lighting::SOURCE),
        shader!(lighting, SOURCE, "MainPS", "ps_5_0", lighting::SOURCE),
        shader!(lighting, SOURCE, "StagePS", "ps_5_0", lighting::SOURCE),
        shader!(lighting, SIMPLE, "MainPS", "ps_5_0", lighting::SIMPLE),
        shader!(capture, SOURCE, "MainVS", "vs_5_0", capture::SOURCE),
        shader!(capture, SOURCE, "MainPS", "ps_5_0", capture::SOURCE),
        shader!(lighting_capture, DEPTH_FILL, "MainVS", "vs_5_0", lighting::capture::DEPTH_FILL),
        shader!(lighting_capture, DEPTH_FILL, "MainPS", "ps_5_0", lighting::capture::DEPTH_FILL),
        shader!(translucency, COMPOSE, "MainVS", "vs_5_0", translucency::COMPOSE),
        shader!(translucency, COMPOSE, "MainPS", "ps_5_0", translucency::COMPOSE),
        shader!(translucency, COMPOSE, "CopyPS", "ps_5_0", translucency::COMPOSE),
        shader!(post_pass, SCREEN_POSITION_VS, "MainVS", "vs_5_0", SCREEN_POSITION_VS),
        shader!(scenery_widget, QUAD, "MainVS", "vs_5_0", scenery::widget::QUAD),
        shader!(scenery_widget, QUAD, "MainPS", "ps_5_0", scenery::widget::QUAD),
        shader!(post_skip, REDUCE, "Main", "cs_5_0", src(REDUCE)),
        shader!(post_skip, DILATE, "Main", "cs_5_0", src(DILATE)),
        shader!(post_skip, MARK, "Main", "vs_5_0", src(MARK)),
        shader!(post_skip, COPY, "Vertex", "vs_5_0", COPY),
        shader!(post_skip, COPY, "Pixel", "ps_5_0", COPY),
        // (the looks: each built source, `look::source` of its file)
        shader!(lava, SOURCE, "ShapeVS", "vs_5_0", lava::look_source()),
        shader!(lava, SOURCE, "ScreenVS", "vs_5_0", lava::look_source()),
        shader!(lava, SOURCE, "LookShape0", "ps_5_0", lava::look_source()),
        shader!(lava, SOURCE, "LookShape1", "ps_5_0", lava::look_source()),
        shader!(lava, SOURCE, "LookShape2", "ps_5_0", lava::look_source()),
        shader!(lava, SOURCE, "Heat", "ps_5_0", lava::look_source()),
        shader!(lava, SOURCE, "Churn", "ps_5_0", lava::look_source()),
        shader!(wind, SOURCE, "ShapeVS", "vs_5_0", wind::look_source()),
        shader!(wind, SOURCE, "ScreenVS", "vs_5_0", wind::look_source()),
        shader!(wind, SOURCE, "Wind", "ps_5_0", wind::look_source()),
        shader!(holiday, SOURCE, "ShapeVS", "vs_5_0", holiday::look_source()),
        shader!(holiday, SOURCE, "ScreenVS", "vs_5_0", holiday::look_source()),
        shader!(holiday, SOURCE, "HolidayMenu", "ps_5_0", holiday::look_source()),
        shader!(hole, SOURCE, "ShapeVS", "vs_5_0", hole::look_source()),
        shader!(hole, SOURCE, "ScreenVS", "vs_5_0", hole::look_source()),
        shader!(hole, SOURCE, "Lens", "ps_5_0", hole::look_source()),
        shader!(ko_zoom, SOURCE, "ShapeVS", "vs_5_0", ko_zoom::look_source()),
        shader!(ko_zoom, SOURCE, "ScreenVS", "vs_5_0", ko_zoom::look_source()),
        shader!(ko_zoom, SOURCE, "Impact", "ps_5_0", ko_zoom::look_source()),
        shader!(wheel_fx, SOURCE, "ShapeVS", "vs_5_0", wheel_fx::look_source()),
        shader!(wheel_fx, SOURCE, "ScreenVS", "vs_5_0", wheel_fx::look_source()),
        shader!(wheel_fx, SOURCE, "Combat", "ps_5_0", wheel_fx::look_source()),
        shader!(blackout, SOURCE, "ShapeVS", "vs_5_0", blackout::look_source()),
        shader!(blackout, SOURCE, "ScreenVS", "vs_5_0", blackout::look_source()),
        shader!(blackout, SOURCE, "Blackout", "ps_5_0", blackout::look_source()),
        shader!(flood, TROPICAL, "ShapeVS", "vs_5_0", flood(FloodStyle::Tropical)),
        shader!(flood, TROPICAL, "ScreenVS", "vs_5_0", flood(FloodStyle::Tropical)),
        shader!(flood, TROPICAL, "Water", "ps_5_0", flood(FloodStyle::Tropical)),
        shader!(flood, TROPICAL, "Sense", "ps_5_0", flood(FloodStyle::Tropical)),
        shader!(flood, STORM, "ShapeVS", "vs_5_0", flood(FloodStyle::Storm)),
        shader!(flood, STORM, "ScreenVS", "vs_5_0", flood(FloodStyle::Storm)),
        shader!(flood, STORM, "Storm", "ps_5_0", flood(FloodStyle::Storm)),
        shader!(flood, STORM, "Flood", "ps_5_0", flood(FloodStyle::Storm)),
        shader!(flood, STORM, "Rain", "ps_5_0", flood(FloodStyle::Storm)),
        shader!(flood, STORM, "Sea", "ps_5_0", flood(FloodStyle::Storm)),
        shader!(flood, STORM, "Shared", "ps_5_0", flood(FloodStyle::Storm)),
        shader!(flood, STORM, "Bands", "ps_5_0", flood(FloodStyle::Storm)),
        shader!(flood, ICE, "ShapeVS", "vs_5_0", flood(FloodStyle::Ice)),
        shader!(flood, ICE, "ScreenVS", "vs_5_0", flood(FloodStyle::Ice)),
        shader!(flood, ICE, "Ice", "ps_5_0", flood(FloodStyle::Ice)),
        // (a custom stage's own shapes and snow: a shape per entry of mvs_stage::LOOK_ENTRIES)
        shader!(card, SOURCE, "ShapeVS", "vs_5_0", card::look_source()),
        shader!(card, SOURCE, "ScreenVS", "vs_5_0", card::look_source()),
        shader!(card, SOURCE, "LookShape0", "ps_5_0", card::look_source()),
        shader!(decor, SOURCE, "ShapeVS", "vs_5_0", decor::look_source()),
        shader!(decor, SOURCE, "ScreenVS", "vs_5_0", decor::look_source()),
        shader!(decor, SOURCE, "LookShape0", "ps_5_0", decor::look_source()),
        shader!(decor, SOURCE, "LookShape1", "ps_5_0", decor::look_source()),
        shader!(decor, SOURCE, "LookShape2", "ps_5_0", decor::look_source()),
        shader!(decor, SOURCE, "LookShape3", "ps_5_0", decor::look_source()),
        shader!(decor, SOURCE, "LookShape4", "ps_5_0", decor::look_source()),
        shader!(decor, SOURCE, "LookShape5", "ps_5_0", decor::look_source()),
        shader!(decor, SOURCE, "LookShape6", "ps_5_0", decor::look_source()),
        shader!(decor, SOURCE, "LookShape7", "ps_5_0", decor::look_source()),
        shader!(scene, SOURCE, "ShapeVS", "vs_5_0", scene_source()),
        shader!(scene, SOURCE, "ScreenVS", "vs_5_0", scene_source()),
        shader!(scene, SOURCE, "LookShape0", "ps_5_0", scene_source()),
        shader!(scene, SOURCE, "LookShape1", "ps_5_0", scene_source()),
        shader!(scene, SOURCE, "Dusk", "ps_5_0", scene_source()),
        shader!(stage_look, SOURCE, "ShapeVS", "vs_5_0", stage_look::look_source()),
        shader!(stage_look, SOURCE, "ScreenVS", "vs_5_0", stage_look::look_source()),
        shader!(stage_look, SOURCE, "LookShape0", "ps_5_0", stage_look::look_source()),
        shader!(stage_look, SOURCE, "LookShape1", "ps_5_0", stage_look::look_source()),
        shader!(stage_look, SOURCE, "LookShape2", "ps_5_0", stage_look::look_source()),
        shader!(stage_look, SOURCE, "Snow", "ps_5_0", stage_look::look_source()),
        // (a stage's winter hazards: its shapes and the blizzard)
        shader!(winter, SOURCE, "ShapeVS", "vs_5_0", winter::look_source()),
        shader!(winter, SOURCE, "ScreenVS", "vs_5_0", winter::look_source()),
        shader!(winter, SOURCE, "LookShape0", "ps_5_0", winter::look_source()),
        shader!(winter, SOURCE, "LookShape1", "ps_5_0", winter::look_source()),
        shader!(winter, SOURCE, "LookShape2", "ps_5_0", winter::look_source()),
        shader!(winter, SOURCE, "LookShape3", "ps_5_0", winter::look_source()),
        shader!(winter, SOURCE, "LookShape4", "ps_5_0", winter::look_source()),
        shader!(winter, SOURCE, "Blizzard", "ps_5_0", winter::look_source()),
        // (Rain and Thunder share one shader file)
        shader!(weather, RAIN, "ShapeVS", "vs_5_0", weather_source(WeatherKind::Rain)),
        shader!(weather, RAIN, "ScreenVS", "vs_5_0", weather_source(WeatherKind::Rain)),
        shader!(weather, RAIN, "RainSky", "ps_5_0", weather_source(WeatherKind::Rain)),
        shader!(weather, RAIN, "RainFall", "ps_5_0", weather_source(WeatherKind::Rain)),
        shader!(weather, RAIN, "ThunderSky", "ps_5_0", weather_source(WeatherKind::Thunder)),
        shader!(weather, RAIN, "ThunderRain", "ps_5_0", weather_source(WeatherKind::Thunder)),
        shader!(weather_snow, SOURCE, "ShapeVS", "vs_5_0", weather_source(WeatherKind::Snow)),
        shader!(weather_snow, SOURCE, "ScreenVS", "vs_5_0", weather_source(WeatherKind::Snow)),
        shader!(weather_snow, SOURCE, "Cold", "ps_5_0", weather_source(WeatherKind::Snow)),
        shader!(weather_snow, SOURCE, "Flakes", "ps_5_0", weather_source(WeatherKind::Snow)),
        // (Sunny, Sunset and Night share one shader file)
        shader!(weather, SUN, "ShapeVS", "vs_5_0", weather_source(WeatherKind::Sunny)),
        shader!(weather, SUN, "ScreenVS", "vs_5_0", weather_source(WeatherKind::Sunny)),
        shader!(weather, SUN, "Sunny", "ps_5_0", weather_source(WeatherKind::Sunny)),
        shader!(weather, SUN, "Sunset", "ps_5_0", weather_source(WeatherKind::Sunset)),
        shader!(weather, SUN, "Night", "ps_5_0", weather_source(WeatherKind::Night)),
        // (Sunny's and Sunset's share of sky, counted once a frame)
        shader!(weather_share, SOURCE, "Main", "cs_5_0", crate::weather::share::SOURCE),
        // (the hidden Rave: its house and the four fixtures' shapes)
        shader!(weather_rave, SOURCE, "ShapeVS", "vs_5_0", weather_source(WeatherKind::Rave)),
        shader!(weather_rave, SOURCE, "ScreenVS", "vs_5_0", weather_source(WeatherKind::Rave)),
        shader!(weather_rave, SOURCE, "LookShape0", "ps_5_0", weather_source(WeatherKind::Rave)),
        shader!(weather_rave, SOURCE, "LookShape1", "ps_5_0", weather_source(WeatherKind::Rave)),
        shader!(weather_rave, SOURCE, "LookShape2", "ps_5_0", weather_source(WeatherKind::Rave)),
        shader!(weather_rave, SOURCE, "LookShape3", "ps_5_0", weather_source(WeatherKind::Rave)),
        shader!(weather_rave, SOURCE, "House", "ps_5_0", weather_source(WeatherKind::Rave)),
    ]
}

#[cfg(test)]
mod look_tests {
    use super::shaders;
    use crate::flood::FloodStyle;
    use crate::look::{LookFile, entries};

    /// Every entry each look compiles is listed with that look's source, so Linux finds its blob.
    #[test]
    fn every_look_entry_is_listed() {
        let snow = |indoor| crate::weather::form(crate::weather::WeatherKind::Snow, indoor).expect("written");
        let looks = [
            (crate::lava::look_file(), crate::lava::look_source()),
            (crate::wind::look_file(), crate::wind::look_source()),
            (crate::menuscene::holiday::look_file(), crate::menuscene::holiday::look_source()),
            (crate::hole::look_file(), crate::hole::look_source()),
            (crate::card::look_file(), crate::card::look_source()),
            (crate::ko_zoom::look_file(), crate::ko_zoom::look_source()),
            (crate::wheel_fx::look_file(), crate::wheel_fx::look_source()),
            (crate::blackout::look_file(), crate::blackout::look_source()),
            (crate::flood::look_file(FloodStyle::Tropical), crate::flood::look_source(FloodStyle::Tropical)),
            (crate::flood::look_file(FloodStyle::Storm), crate::flood::look_source(FloodStyle::Storm)),
            (crate::flood::look_file(FloodStyle::Ice), crate::flood::look_source(FloodStyle::Ice)),
            (super::scene_file(), super::scene_source()),
            (crate::stage_look::look_file(), crate::stage_look::look_source()),
            (crate::decor::look_file(), crate::decor::look_source()),
            (crate::winter::look_file(), crate::winter::look_source()),
            (snow(false).file, snow(false).source()),
            (snow(true).file, snow(true).source()),
        ];
        // (and every weather's form, indoors and out)
        let weathers = crate::weather::WeatherKind::ALL
            .into_iter()
            .flat_map(|k| [crate::weather::form(k, false), crate::weather::form(k, true)])
            .flatten()
            .map(|f| {
                let src = f.source();
                (f.file, src)
            });
        let looks: Vec<(LookFile, String)> = looks.into_iter().chain(weathers).collect();
        let list = shaders();
        for (file, src) in &looks {
            for (entry, target) in entries(file) {
                assert!(
                    list.iter().any(|s| s.entry == entry && s.target == target && &s.src == src),
                    "{entry} {target} of a look is not listed in src/shaders.rs"
                );
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::shaders;
    use crate::lighting::d3d_compile as compile;
    use mvs_d3d::dxbc_key;

    /// With `MVS_WRITE_DXBC=<dir>`, writes every blob and `keys.txt` to `<dir>` instead, and fails.
    #[test]
    fn the_committed_dxbc_is_what_d3dcompile_makes() {
        let list = shaders();
        let made = |s: &super::Shader| compile(&s.src, s.entry, s.target).unwrap_or_else(|e| panic!("{}: {e}", s.name));
        let line = |s: &super::Shader| format!("{} {:016x}", s.name, dxbc_key(&s.src, s.entry, s.target));
        if let Some(dir) = std::env::var_os("MVS_WRITE_DXBC") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).expect("create the blob folder");
            let mut keys = String::new();
            for s in &list {
                std::fs::write(dir.join(format!("{}.dxbc", s.name)), made(s)).expect("write a blob");
                keys += &line(s);
                keys.push('\n');
            }
            std::fs::write(dir.join("keys.txt"), keys).expect("write keys.txt");
            panic!("written, run again without MVS_WRITE_DXBC");
        }
        let keys = include_str!("../shaders/keys.txt");
        // (compiling them all takes a minute: a shader proven before, with this source, blob, compiler and call, is not
        // compiled again. MVS_ALL_DXBC=1 compiles every one)
        let compiler = std::path::Path::new(&std::env::var_os("SystemRoot").expect("SystemRoot"))
            .join("System32/d3dcompiler_47.dll");
        let compiler = fnv(&[&std::fs::read(compiler).expect("the compiler"), include_bytes!("lighting.rs")]);
        let proven = std::env::current_exe().expect("this program").with_file_name("proven-shaders.txt");
        let before = std::fs::read_to_string(&proven).unwrap_or_default();
        let before: std::collections::HashSet<&str> =
            if std::env::var_os("MVS_ALL_DXBC").is_some() { Default::default() } else { before.lines().collect() };
        let stamp = |s: &super::Shader| format!("{} {:016x} {compiler:016x}", line(s), fnv(&[s.dxbc]));
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..std::env::var("MVS_MAX_THREADS").ok().and_then(|n| n.parse().ok()).unwrap_or(4) {
                scope.spawn(|| {
                    while let Some(s) = list.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        if !before.contains(stamp(s).as_str()) {
                            assert!(made(s) == s.dxbc, "{}: the committed blob is not what D3DCompile makes", s.name);
                        }
                    }
                });
            }
        });
        for s in &list {
            let line = line(s);
            assert!(keys.lines().any(|l| l == line), "keys.txt does not hold `{line}`");
        }
        let stamps: Vec<String> = list.iter().map(stamp).collect();
        std::fs::write(&proven, stamps.join("\n")).expect("write the proven shaders");
    }

    /// FNV-1a 64 over the parts, a 0 byte after each.
    fn fnv(parts: &[&[u8]]) -> u64 {
        parts
            .iter()
            .flat_map(|p| p.iter().chain(&[0]))
            .fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
    }
}

#[cfg(all(test, not(windows)))]
mod linux_tests {
    use super::shaders;
    use mvs_d3d::dxbc_key;

    /// A source edited on Windows without its blobs made again fails here: every listed shader's current key is in
    /// `keys.txt` under its name, with a blob, and no blob in `shaders/` is unlisted.
    #[test]
    fn every_listed_shader_has_its_blob() {
        let list = shaders();
        let keys = include_str!("../shaders/keys.txt");
        for s in &list {
            let line = format!("{} {:016x}", s.name, dxbc_key(&s.src, s.entry, s.target));
            assert!(keys.lines().any(|l| l == line), "keys.txt does not hold `{line}`: regenerate the blobs");
            assert!(!s.dxbc.is_empty(), "{}: the blob is empty", s.name);
        }
        for l in keys.lines() {
            let name = l.split_once(' ').map_or(l, |(n, _)| n);
            assert!(list.iter().any(|s| s.name == name), "keys.txt names `{name}`, which src/shaders.rs does not list");
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
        for entry in std::fs::read_dir(&dir).expect("read the blob folder") {
            let file = entry.expect("a blob folder entry").file_name().into_string().expect("a UTF-8 file name");
            if let Some(name) = file.strip_suffix(".dxbc") {
                assert!(list.iter().any(|s| s.name == name), "{file} is not listed in src/shaders.rs");
            }
        }
    }
}
