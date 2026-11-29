//! App icons for front ends that show pictures (the desktop app): the image file the platform finds for an icon name
//! (`Package::icon`, `Launcher::icon`), read through the host.

use std::path::Path;

use crate::inventory::Housekeeper;

/// Icons larger than this are not read: an app icon is a few kilobytes, and a front end holds many at once.
pub const ICON_LIMIT: usize = 512 * 1024;

/// An icon's image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    /// `image/png` or `image/svg+xml`.
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
}

/// The media type of an image file front ends can show, told from its name.
fn media_type(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

impl Housekeeper {
    /// The image of the icon `name`: a name in the icon theme (`firefox`) or an absolute path, as launchers give it.
    /// `None` when the platform finds no PNG or SVG file for it, or the file is larger than [`ICON_LIMIT`] or cannot
    /// be read.
    pub fn icon(&self, name: &str) -> Option<Icon> {
        let path = self.platform.icon_file(&self.host, name)?;
        let media_type = media_type(&path)?;
        let bytes = self.host.read_head(&path, ICON_LIMIT + 1).ok()?;
        (!bytes.is_empty() && bytes.len() <= ICON_LIMIT).then_some(Icon { media_type, bytes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub::{Stub, housekeeper};
    use crate::testing::{Fixture, HOME};

    #[test]
    fn reads_png_and_svg_icons_and_refuses_other_or_oversized_files() {
        let fixture = Fixture::new();
        let icons = format!("{HOME}/icons");
        fixture.file(&format!("{icons}/app.png"), b"\x89PNG");
        fixture.file(&format!("{icons}/vector.svg"), "<svg/>");
        fixture.file(&format!("{icons}/old.xpm"), "/* XPM */");
        fixture.file(&format!("{icons}/huge.png"), vec![0u8; ICON_LIMIT + 1]);
        let hk = housekeeper(
            &fixture,
            "",
            vec![Stub {
                id: "stub",
                ..Stub::default()
            }],
        );

        let png = hk.icon("app").unwrap();
        assert_eq!((png.media_type, png.bytes.as_slice()), ("image/png", &b"\x89PNG"[..]));
        assert_eq!(hk.icon("vector").unwrap().media_type, "image/svg+xml");
        assert_eq!(hk.icon("old"), None, "XPM is not shown");
        assert_eq!(hk.icon("huge"), None, "larger than the limit");
        assert_eq!(hk.icon("missing"), None);
    }
}
