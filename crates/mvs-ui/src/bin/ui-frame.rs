//! Draws one widget class of a UI bundle to a PNG through the element batches: the class instantiated, laid out
//! over the target at a DPI scale, one of its animations applied at a time, painted and drawn over a grey
//! target, read back. `--tree` prints the class's widgets instead (kind, name and text, nested), for a widget's
//! name to find.
//!
//! Usage: ui-frame --class <name> [--bundle hud] [--anim <name>@<seconds> ...] [--size 1920x1080]
//! [--scale <dpi>] [--time <seconds>] [--out <file.png>] [--tree]

use std::path::PathBuf;

use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use mvs_render::gpu::{Gpu, TexDesc, TexKind, TexViews};
use mvs_render::image::write_png;
use mvs_render::{Assets, Error as RenderError};
use mvs_store::{Store, dev_store_dir};
use mvs_ui::element::{ElementList, Ui};
use mvs_ui::slate::{Geometry, apply_anim, instantiate, layout, paint};
use mvs_ui::{Bundle, Fonts};

struct Args {
    class: String,
    bundle: String,
    anims: Vec<(String, f64)>,
    size: [u32; 2],
    time: f64,
    scale: f64,
    out: PathBuf,
    tree: bool,
    highlight: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        class: String::new(),
        bundle: "hud".into(),
        anims: Vec::new(),
        size: [1920, 1080],
        time: 0.0,
        // DefaultEngine.ini's UIScaleCurve at 1080 lines (ShortestSide).
        scale: 0.75,
        out: PathBuf::from("ui-frame.png"),
        tree: false,
        highlight: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut v = || it.next().ok_or_else(|| format!("{k}: no value"));
        match k.as_str() {
            "--class" => a.class = v()?,
            "--bundle" => a.bundle = v()?,
            "--anim" => {
                let s = v()?;
                let (n, at) = s.split_once('@').ok_or("--anim: <name>@<seconds>")?;
                a.anims.push((n.to_string(), at.parse().map_err(|e| format!("--anim: {e}"))?));
            }
            "--scale" => a.scale = v()?.parse().map_err(|e| format!("--scale: {e}"))?,
            "--time" => a.time = v()?.parse().map_err(|e| format!("--time: {e}"))?,
            "--out" => a.out = PathBuf::from(v()?),
            "--tree" => a.tree = true,
            "--highlight" => a.highlight = true,
            "--size" => {
                let s = v()?;
                let (w, h) = s.split_once('x').ok_or("--size: WxH")?;
                a.size = [w.parse().map_err(|_| "--size: W")?, h.parse().map_err(|_| "--size: H")?];
            }
            _ => return Err(format!("unknown argument {k}")),
        }
    }
    if a.class.is_empty() && !a.highlight {
        return Err("usage: ui-frame --class <name> [--bundle hud] [--anim <name>@<s> ...] [--size WxH] [--scale <dpi>] [--time <s>] \
                    [--out <png>] [--tree | --highlight]"
            .into());
    }
    Ok(a)
}

fn run() -> Result<(), String> {
    let a = args()?;
    let e = |x: RenderError| x.to_string();
    let store = Store::open(dev_store_dir()).map_err(|x| x.to_string())?;
    if a.tree {
        let bundle = Bundle::load(&store, &a.bundle).map_err(|x| x.to_string())?;
        let tree = instantiate(&bundle, &a.class, &a.class);
        print_tree(&tree, tree.root(), 0);
        return Ok(());
    }
    let gpu = Gpu::new(None, false).map_err(e)?;
    let assets = Assets::open(Store::open(dev_store_dir()).map_err(|x| x.to_string())?, &gpu).map_err(e)?;
    let bundle = Bundle::load(&store, &a.bundle).map_err(|x| x.to_string())?;
    bundle.register_map_pictures(&assets);
    let mut fonts = Fonts::new(&store, &bundle).map_err(|x| x.to_string())?;
    // (--highlight: the KO cam's tag and hint and the play of the match's card, `--time` seconds into each)
    if a.highlight {
        let mut list = ElementList::default();
        mvs_ui::hud::highlight::draw_ko_cam_tag(a.size, 1, a.time, true, &mut fonts, &mut list);
        mvs_ui::hud::highlight::draw_skip_hint(a.size, 3, a.time, None, &mut fonts, &mut list);
        let card = mvs_ui::hud::highlight::PlayCard::new(
            "Player One".to_owned(),
            "Shaggy",
            Some((48.0, true)),
            [0.12, 0.44, 0.88, 1.0],
        );
        mvs_ui::hud::highlight::draw_play_card(a.size, 5, a.time, &card, &mut fonts, &mut list);
        return finish(&a, &gpu, &assets, &mut fonts, &list);
    }
    let mut tree = instantiate(&bundle, &a.class, &a.class);
    let scale = a.scale;
    let area = Geometry { pos: [0.0, 0.0], size: [f64::from(a.size[0]) / scale, f64::from(a.size[1]) / scale] };
    layout(&mut tree, &mut fonts, area, scale);
    for (name, at) in &a.anims {
        let root = tree.root();
        apply_anim(&mut tree, root, bundle.anim(&a.class, name), *at, 0.0);
    }
    if !a.anims.is_empty() {
        layout(&mut tree, &mut fonts, area, scale);
    }
    let mut list = ElementList::default();
    tree.set_time(a.time);
    paint(&tree, &mut fonts, &mut list, 1.0);
    finish(&a, &gpu, &assets, &mut fonts, &list)
}

/// Draws `list` over a grey target and writes the PNG.
fn finish(a: &Args, gpu: &Gpu, assets: &Assets, fonts: &mut Fonts, list: &ElementList) -> Result<(), String> {
    let e = |x: RenderError| x.to_string();
    let [w, h] = a.size;
    let grey = [0x40u8, 0x40, 0x40, 0xff].repeat((w * h) as usize);
    let target = gpu
        .texture(
            &TexDesc {
                kind: TexKind::D2,
                size: [w, h, 1],
                mips: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                views: TexViews { srv: true, rtv: true, ..Default::default() },
            },
            &[mvs_render::gpu::Subresource { data: &grey, row_pitch: w * 4, slice_pitch: 0 }],
        )
        .map_err(e)?;
    let mut ui = Ui::new(gpu, assets).map_err(|x| x.to_string())?;
    ui.time = Some(a.time);
    ui.draw(gpu, assets, fonts, list, &target).map_err(|x| x.to_string())?;
    let px = gpu.read_texture(&target).map_err(e)?;
    write_png(&a.out, w, h, &px)?;
    println!("{} elements, {}", list.elements.len(), a.out.display());
    Ok(())
}

/// `w` and the widgets under it, one a line: kind, name and its text where it has one.
fn print_tree(tree: &mvs_ui::slate::Tree, w: mvs_ui::slate::WidgetId, depth: usize) {
    let x = tree.widget(w);
    let text = if x.text.is_empty() { String::new() } else { format!(" {:?}", x.text) };
    println!("{:width$}{} {}{text}", "", x.kind, x.name, width = depth * 2);
    for &c in &x.children {
        print_tree(tree, c, depth + 1);
    }
}

fn main() {
    // (DXVK-native's settings, before any thread: the device reads them)
    mvs_d3d::set_linux_wsi();
    if let Err(e) = run() {
        eprintln!("ui-frame: {e}");
        std::process::exit(1);
    }
}
