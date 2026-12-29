//! Card and fly-through share the stage select backdrop. Match shots use a disposable
//! profile, with the in-memory layout set directly on an offline match.

mod overlay;

use std::path::Path;
use std::sync::Arc;

use mvs_app::backdrop::{Ask, BackdropHost, MapStage};
use mvs_protocol::weather::Weather;
use mvs_render::assets::Assets;
use mvs_render::gpu::{Gpu, TexDesc, TexKind, TexViews};
use mvs_render::{Passes, Renderer};
use mvs_ui::menu::scene::Backdrop;
use serde_json::{Value, json};

use super::{Options, Package, Result, Scratch, Store, package, validate};

const SIZE: u32 = mvs_render::map_pictures::SIZE;
const STEP: f64 = 1.0 / 60.0;

pub(super) fn run(folder: &Path, store_dir: &Path, options: &Options<'_>) -> Result<Value> {
    let view = options.get("--view").unwrap_or("card");
    let out = Path::new(options.get("--out").ok_or("choose --out <folder> for the picture")?);
    let default_tick = if view == "match" { "300" } else { "90" };
    let tick: u32 = options.get("--tick").unwrap_or(default_tick).parse()?;
    if !(1..=36_000).contains(&tick) {
        return Err("choose a tick from 1 to 36000".into());
    }
    let overlay = options.get("--overlay").is_some();
    let frames: u32 = options.get("--frames").unwrap_or("1").parse()?;
    if options.get("--frames").is_some()
        && (view != "fly" || !(1..=600).contains(&frames) || options.get("--watch").is_some())
    {
        return Err("use --frames 1..600 with --view fly without --watch".into());
    }
    match view {
        "card" | "fly" if options.get("--hazards").is_some() || options.get("--fighters").is_some() => {
            return Err("--hazards and --fighters apply to the match view".into());
        }
        "match" | "card" | "fly" => {}
        _ => return Err("choose --view card, fly or match".into()),
    }
    let prefix = if view == "match" { "shot" } else { view };
    let name = format!("{prefix}-{tick}");
    let path = out.join(format!("{name}.png"));
    let store = Store::open(store_dir)?.base();
    let source = folder.canonicalize()?;
    std::fs::create_dir_all(out)?;
    if out.canonicalize()?.starts_with(source) {
        return Err("save previews outside the stage's source folder".into());
    }
    if let Some(seconds) = options.get("--watch") {
        return super::watch::run(folder, seconds.parse()?, None, Some((out, &name)));
    }
    let p = super::read(folder)?;
    package::activate(vec![p], vec![])?;
    let p = &package::active()[0];
    let data = validate(&store, p, &[])?.stage;
    if view == "match" {
        shoot_match(p, store_dir, &path, tick, options)?;
    } else {
        let card = view == "card";
        let size = if card { [SIZE, SIZE] } else { [1600, 900] };
        backdrop(&store, p, size, tick, frames, card, |k, pixels, camera| {
            if overlay {
                overlay::draw(pixels, size, camera, &data, p.logic.as_ref(), None);
            }
            mvs_app::map_pictures::save(pixels, size, &out.join(format!("{prefix}-{k}.png")), false)?;
            Ok(())
        })?;
    }
    Ok(json!({"revision":p.revision,"view":view,"tick":tick,"frames":frames,"path":path}))
}

fn shoot_match(p: &Package, store: &Path, path: &Path, tick: u32, options: &Options<'_>) -> Result<()> {
    let temp = Scratch::new()?;
    let mut args = crate::parse(
        [
            "--shot",
            &tick.to_string(),
            "--bots",
            "2",
            "--no-audio",
            "--no-ui",
            "--out",
            temp.0.to_str().ok_or("invalid temp folder")?,
        ]
        .into_iter()
        .map(str::to_owned),
    )?;
    args.shell.data = temp.0.clone();
    args.shell.store = Some(store.to_owned());
    args.stage.clone_from(&p.layout.base);
    args.layout = Some(Arc::new(p.layout.clone()));
    args.fighters = Some(options.fighters(None)?);
    args.hazards = options.get("--hazards").is_some();
    if options.get("--overlay").is_some() {
        args.run.first.stage_overlay = Some(overlay::match_frame);
    }
    mvs_audio::out::wasapi::set_muted(true);
    mvs_app::platform::set_background(true);
    crate::run(args)?;
    let shot = temp.0.join(format!("shot-{tick}.png"));
    if !shot.is_file() {
        return Err(format!("the match ended before tick {tick}").into());
    }
    let parent = path.parent().ok_or("missing output folder")?;
    std::fs::create_dir_all(parent)?;
    let staged = parent.join(format!(".shot-{tick}-{}.tmp", std::process::id()));
    let mut out = std::fs::File::create_new(&staged)?;
    let publish = || -> std::io::Result<()> {
        std::io::copy(&mut std::fs::File::open(shot)?, &mut out)?;
        out.sync_all()?;
        drop(out);
        mvs_store::manage::rename_retried(&staged, path)
    };
    if let Err(e) = publish() {
        let _ = std::fs::remove_file(&staged);
        return Err(e.into());
    }
    Ok(())
}

fn backdrop(
    store: &Store,
    p: &Package,
    size: [u32; 2],
    tick: u32,
    frames: u32,
    card: bool,
    mut save: impl FnMut(u32, &mut [u8], &mvs_view::Camera) -> Result<()>,
) -> Result<()> {
    let gpu = Gpu::new(None, false)?;
    let assets = Assets::open(store.clone(), &gpu)?;
    let mut renderer = Renderer::new(gpu, assets, size)?;
    renderer.passes = Passes::ALL;
    renderer.set_decorations(false);
    let target = renderer.gpu().texture(
        &TexDesc {
            kind: TexKind::D2,
            size: [size[0], size[1], 1],
            mips: 1,
            format: mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
            views: TexViews { srv: true, rtv: true, ..Default::default() },
        },
        &[],
    )?;
    let mut host = BackdropHost::seeded(1);
    let stage = MapStage { stage: p.layout.base.clone(), layout: Some(Arc::new(p.layout.clone())) };
    host.want(Some(Backdrop { map: p.map.clone(), weather: Weather::DEFAULT }), 0.);
    let mut open = false;
    let aspect = f64::from(size[0]) / f64::from(size[1]);
    for k in 0..tick + frames - 1 {
        let ask = Ask {
            now: 1. + f64::from(k) * STEP,
            dt: STEP,
            waits: true,
            blocked: false,
            effects: true,
            aspect,
            scenery_open: &mut open,
        };
        host.frame(&mut renderer, ask, |_| Some(stage.clone()));
        if !host.drawing() {
            return Err(format!("could not draw {} on {}", p.name, p.layout.base).into());
        }
        // Match the tile maker's ten-frame exposure warm-up.
        if k + 10 >= tick {
            if card {
                host.draw_still(&mut renderer, &target, aspect, 1.)?;
            } else {
                host.draw(&mut renderer, &target, aspect)?;
            }
        }
        if k + 1 >= tick {
            let mut pixels = renderer.read_back(&target)?;
            save(k + 1, &mut pixels, host.camera().ok_or("the backdrop has no camera")?)?;
        }
    }
    host.leave(&mut renderer);
    Ok(())
}
