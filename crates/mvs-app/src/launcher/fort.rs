// Home. Render Tree Fort once per store, keep the picture beside the custom maps' pictures, release the scene and
// its device; later Homes read the picture.
use mvs_render::gpu::{TexDesc, TexKind, TexViews};
use mvs_render::{Assets, Gpu, Passes, Renderer};
use mvs_ui::launcher::{LauncherUi, paint::picture_texture};
use mvs_view::camera::{look_at, perspective};
use mvs_view::{Camera, FrameInput, FrameTime};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

const W: u32 = 900;
const H: u32 = 840;
type Error = Box<dyn std::error::Error>;
type Portrait = (String, Vec<u8>);
/// The picture's name in the store's picture folder (`map_pictures::FOLDER`).
const PICTURE: &str = "launcher_home";
/// The shot's own version: a change to its camera, size or stage makes the picture again.
const SHOT_VERSION: u32 = 1;

struct Shot {
    pixels: Vec<u8>,
    finn: Portrait,
    jake: Portrait,
    news: Option<Portrait>,
    rail: [Option<Portrait>; 2],
}

impl Shot {
    fn install(self, gpu: &Gpu, ui: &mut LauncherUi) -> Result<(), Error> {
        let upload = |(path, b): Portrait| mvs_render::assets::upload_texture(gpu, &b, &path);
        let finn = upload(self.finn)?;
        let jake = upload(self.jake)?;
        let scene = picture_texture(gpu, W, H, &self.pixels)?;
        ui.set_tree_fort(Some([scene.into(), finn.into(), jake.into()]));
        ui.set_rail_art(self.rail.map(|p| p.and_then(|art| upload(art).ok()).map(Into::into)));
        ui.set_feature_art(self.news.and_then(|art| upload(art).ok()).map(Into::into));
        Ok(())
    }
}

fn render(dir: &Path) -> Result<Shot, Error> {
    let store = mvs_store::Store::open(dir)?;
    let textures = store.kind("texture")?;
    let portrait = |name: &str| -> Result<Portrait, Error> {
        let path = textures.paths().find(|p| p.ends_with(name)).ok_or_else(|| format!("missing portrait {name}"))?;
        Ok((path.to_owned(), textures.bytes(path)?))
    };
    let finn = portrait(".FullPortrait_Finn")?;
    let jake = portrait(".FullPortrait_C005_S00")?;
    let rail = [portrait(".FullPortrait_Velma").ok(), portrait(".FullPortrait_C020").ok()];
    let news = portrait(".FullPortrait_TomAndJerry").ok();
    // (the mods' packs too: the store opens with its mod layer over it)
    let layer: Vec<String> =
        store.mods_layer().into_iter().flat_map(|l| l.kinds.iter().map(|(k, r)| format!("{k}={}", r.file))).collect();
    let shot = format!("{SHOT_VERSION} {W} {H}");
    let file = crate::map_pictures::file(
        store.dir(),
        PICTURE,
        &crate::map_pictures::store_key(&store, &[PICTURE, &shot, &layer.join(",")]),
    );
    let cached = mvs_render::image::read_png(&file).ok().filter(|(w, h, _)| [*w, *h] == [W, H]);
    let pixels = match cached {
        Some((_, _, pixels)) => pixels,
        None => {
            let pixels = draw(&store)?;
            // (a store that cannot be written to draws the scene at each Home)
            if let Err(e) = crate::map_pictures::save(&pixels, [W, H], &file, true) {
                eprintln!("Tree Fort Home: {e}");
            }
            pixels
        }
    };
    Ok(Shot { pixels, finn, jake, news, rail })
}

/// The scene drawn on a device of its own, opaque RGBA8.
fn draw(store: &mvs_store::Store) -> Result<Vec<u8>, Error> {
    let gpu = Gpu::new(None, false)?;
    let assets = Assets::open(store.clone(), &gpu)?;
    let mut r = Renderer::new(gpu, assets, [W, H])?;
    r.passes = Passes::ALL;
    r.set_decorations(false);
    r.set_stage("treehouse")?;
    r.scenery_begin(None, None, None);
    let target = r.gpu().texture(
        &TexDesc {
            kind: TexKind::D2,
            size: [W, H, 1],
            mips: 1,
            format: mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
            views: TexViews { srv: true, rtv: true, ..Default::default() },
        },
        &[],
    )?;
    let origin = [1320., -1100., 905.];
    let camera = Camera {
        origin,
        translated_world_to_view: look_at(origin, [0., -1090., 900.]),
        view_to_clip: perspective(27., f64::from(W) / f64::from(H), 0.1, 5000.),
    };
    r.scenery_tick(1. / 30., None, None);
    r.scenery_frame(1., None, None);
    let frame = FrameInput {
        tick: 0,
        alpha: 1.,
        time: FrameTime { game: 0., real: 0., delta: 1. / 30. },
        camera: &camera,
        fighters: &[],
        actors: &[],
        events: &[],
    };
    r.draw(&frame, None, Some(&target))?;
    let mut pixels = r.gpu().read_texture(&target)?;
    // The scene target's alpha isn't coverage.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    Ok(pixels)
}

pub(super) struct Worker(Option<Receiver<Shot>>);
impl Worker {
    pub(super) fn start(dir: PathBuf) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("Tree Fort Home".into()).spawn(move || match render(&dir) {
            Ok(shot) => {
                let _ = tx.send(shot);
            }
            Err(e) => eprintln!("Tree Fort Home: {e}"),
        })?;
        Ok(Self(Some(rx)))
    }
    pub(super) fn poll(&mut self, gpu: &Gpu, ui: &mut LauncherUi) -> bool {
        let Some(rx) = &self.0 else {
            return true;
        };
        match rx.try_recv() {
            Ok(shot) => {
                self.0 = None;
                if let Err(e) = shot.install(gpu, ui) {
                    eprintln!("Tree Fort Home: {e}");
                    return false;
                }
                true
            }
            Err(TryRecvError::Disconnected) => false,
            Err(TryRecvError::Empty) => true,
        }
    }
}
pub(super) fn enabled() -> bool {
    mvs_ui::launcher::tree_fort_enabled()
}
