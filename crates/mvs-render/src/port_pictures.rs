//! (the port's own) Pictures of the port's own screens shipped in the program (`res/`), served by name wherever a
//! brush names a texture, as `port_icons` are: never one of the build's files.

/// The launcher's Mods page with three example mods (`launcher-shots --only mods-list --mods <a folder of
/// "Example mod <n>.pak">`): the mods' news page.
pub const NEWS_MODS: &str = "port_picture_news_mods";

/// The PNG of the picture `name`; None for a name that is not the port's.
pub fn png(name: &str) -> Option<&'static [u8]> {
    match name {
        NEWS_MODS => Some(include_bytes!("../res/news-mods.png")),
        _ => None,
    }
}

/// Whether `name` is one of these pictures.
pub fn is_port_picture(name: &str) -> bool {
    png(name).is_some()
}
