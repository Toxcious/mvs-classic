//! (the port's own, dev) A film shot twice in the studio, on a dark backdrop and on a light one, made into pictures
//! with an alpha channel: what the backdrop shows through is clear, so an editor lays the clip over anything.

use std::path::{Path, PathBuf};

use mvs_render::image::{read_png, write_png};

const HELP: &str = "\
film-matte <dark dir> <light dir> <out dir> [--backdrop r,g,b]

The two folders hold the pictures (film-<n>.png) of one film shot twice with `studio`: once on black
([0, 0, 0]) and once on a light backdrop ([0.5, 0.5, 0.5]), both with the camera keys' `vignette` 0 and
nothing else changed. A match replays the same, so the two differ only where the backdrop shows. Each
picture of <out dir> is the dark one with an alpha channel: clear where the light one is the whole
backdrop brighter, solid where the two are the same, between the two at soft edges, glows and smoke.
The colour is stored straight (not multiplied by its alpha), as a PNG's is.

  --backdrop r,g,b   the light backdrop as the pictures show it (0 to 255); without it, the largest
                     difference in the first picture, which is right when a part of it is bare backdrop
";

fn pictures(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("film-") && name.ends_with(".png")
        })
        .collect();
    v.sort();
    Ok(v)
}

/// The dark picture with its alpha from the light one: `backdrop` is the light backdrop's colour as shown.
fn matte(dark: &[u8], light: &[u8], backdrop: [f32; 3]) -> Vec<u8> {
    let mut out = dark.to_vec();
    for ((o, d), l) in out.as_chunks_mut::<4>().0.iter_mut().zip(dark.as_chunks::<4>().0).zip(light.as_chunks::<4>().0)
    {
        // (the share of the backdrop that shows: the most any channel says)
        let mut clear = 0.0f32;
        for k in 0..3 {
            if backdrop[k] > 0.0 {
                clear = clear.max((f32::from(l[k]) - f32::from(d[k])) / backdrop[k]);
            }
        }
        let alpha = (1.0 - clear).clamp(0.0, 1.0);
        for k in 0..3 {
            let c = if alpha > 0.0 { f32::from(d[k]) / alpha } else { 0.0 };
            o[k] = (c + 0.5).clamp(0.0, 255.0) as u8;
        }
        o[3] = (alpha * 255.0 + 0.5) as u8;
    }
    out
}

/// The largest difference of each channel between the two pictures.
fn largest(dark: &[u8], light: &[u8]) -> [f32; 3] {
    let mut most = [0.0f32; 3];
    for (d, l) in dark.as_chunks::<4>().0.iter().zip(light.as_chunks::<4>().0) {
        for k in 0..3 {
            most[k] = most[k].max(f32::from(l[k]) - f32::from(d[k]));
        }
    }
    most
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut backdrop = None;
    let mut rest = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            "--backdrop" => {
                let v = args.next().ok_or("--backdrop: no value")?;
                let c: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                let [r, g, b] = c[..] else { return Err(format!("--backdrop: {v}: not r,g,b")) };
                backdrop = Some([r, g, b]);
            }
            _ => rest.push(PathBuf::from(a)),
        }
    }
    let [dark, light, out] = &rest[..] else {
        return Err("usage: film-matte <dark dir> <light dir> <out dir> (--help)".to_owned());
    };
    let (darks, lights) = (pictures(dark)?, pictures(light)?);
    if darks.is_empty() || darks.len() != lights.len() {
        return Err(format!("{} pictures on the dark backdrop, {} on the light one", darks.len(), lights.len()));
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for (d, l) in darks.iter().zip(&lights) {
        let name = d.file_name().expect("a picture's name");
        if l.file_name() != Some(name) {
            return Err(format!("{} has no picture of its name on the light backdrop", d.display()));
        }
        let (w, h, dark) = read_png(d)?;
        let (lw, lh, light) = read_png(l)?;
        if (w, h) != (lw, lh) {
            return Err(format!("{}: {w}x{h} on the dark backdrop, {lw}x{lh} on the light one", d.display()));
        }
        let b = *backdrop.get_or_insert_with(|| largest(&dark, &light));
        write_png(&out.join(name), w, h, &matte(&dark, &light, b))?;
    }
    let b = backdrop.unwrap_or_default();
    println!("{}: {} pictures, the backdrop {:.0},{:.0},{:.0}", out.display(), darks.len(), b[0], b[1], b[2]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backdrop_is_clear_a_fighter_solid_and_an_edge_between() {
        // (bare backdrop, a solid pixel, a pixel half covered by a colour of 200)
        let dark = [0, 0, 0, 255, 90, 60, 30, 255, 100, 100, 100, 255];
        let light = [180, 180, 180, 255, 90, 60, 30, 255, 190, 190, 190, 255];
        let b = largest(&dark, &light);
        assert_eq!(b, [180.0; 3]);
        assert_eq!(matte(&dark, &light, b), [0, 0, 0, 0, 90, 60, 30, 255, 200, 200, 200, 128]);
    }
}
