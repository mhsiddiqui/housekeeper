//! Finding an app's icon the way the freedesktop.org icon theme specification does, for the theme every app installs
//! into: `hicolor` in `~/.icons` and each `icons` folder of the XDG data directories (which include Flatpak's
//! exports), then `/usr/share/pixmaps`. Scalable icons come first, then the larger sizes, which scale down well.

use std::path::{Path, PathBuf};

use housekeeper_core::{FileType, Host};

use crate::xdg;

/// `hicolor` size folders, best first.
const SIZES: &[&str] = &[
    "128x128", "256x256", "96x96", "64x64", "512x512", "48x48", "32x32", "24x24", "22x22", "16x16",
];

/// The image file of icon `name`: an absolute path (as Snap's and AppImages' launchers give) that is a PNG or SVG file,
/// or a name looked up in `hicolor`, then in `/usr/share/pixmaps`. A name with a `/` that is not absolute is refused.
pub(crate) fn icon_file(host: &Host, name: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        let path = PathBuf::from(name);
        return (is_image(&path) && is_file(host, &path)).then_some(path);
    }
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return None;
    }
    let mut roots = vec![host.home().join(".icons")];
    roots.extend(xdg::data_dirs(host).into_iter().map(|dir| dir.join("icons")));
    let theme = |root: &PathBuf| root.join("hicolor");
    let scalable = roots
        .iter()
        .map(|root| theme(root).join("scalable/apps").join(format!("{name}.svg")));
    let sized = SIZES.iter().flat_map(|size| {
        roots
            .iter()
            .map(move |root| theme(root).join(size).join("apps").join(format!("{name}.png")))
    });
    let pixmaps = ["png", "svg"]
        .iter()
        .map(|ext| Path::new("/usr/share/pixmaps").join(format!("{name}.{ext}")))
        .chain(std::iter::once(Path::new("/usr/share/pixmaps").join(name)).filter(|path| is_image(path)));
    scalable.chain(sized).chain(pixmaps).find(|path| is_file(host, path))
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png") || ext.eq_ignore_ascii_case("svg"))
}

fn is_file(host: &Host, path: &Path) -> bool {
    matches!(host.file_type(path), Some(FileType::File { .. }))
}

#[cfg(test)]
mod tests {
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    use super::*;

    #[test]
    fn prefers_scalable_then_large_icons_then_pixmaps() {
        let fixture = Fixture::new();
        let host = fixture.host_with_vars(FakeRunner::new(), &[("XDG_DATA_DIRS", "/usr/share")]);
        let hicolor = "/usr/share/icons/hicolor";
        fixture.file(&format!("{hicolor}/48x48/apps/editor.png"), "png");
        fixture.file(&format!("{hicolor}/256x256/apps/editor.png"), "png");
        assert_eq!(
            icon_file(&host, "editor"),
            Some(PathBuf::from(format!("{hicolor}/256x256/apps/editor.png")))
        );

        fixture.file(&format!("{hicolor}/scalable/apps/editor.svg"), "<svg/>");
        assert_eq!(
            icon_file(&host, "editor"),
            Some(PathBuf::from(format!("{hicolor}/scalable/apps/editor.svg")))
        );

        fixture.file(&format!("{HOME}/.local/share/icons/hicolor/64x64/apps/mine.png"), "png");
        assert_eq!(
            icon_file(&host, "mine"),
            Some(PathBuf::from(format!(
                "{HOME}/.local/share/icons/hicolor/64x64/apps/mine.png"
            ))),
            "the user's own data folder comes first"
        );

        fixture.file("/usr/share/pixmaps/old.png", "png");
        assert_eq!(
            icon_file(&host, "old"),
            Some(PathBuf::from("/usr/share/pixmaps/old.png"))
        );
        fixture.file("/usr/share/pixmaps/named.svg", "<svg/>");
        assert_eq!(
            icon_file(&host, "named.svg"),
            Some(PathBuf::from("/usr/share/pixmaps/named.svg"))
        );
        assert_eq!(icon_file(&host, "nothing"), None);
    }

    #[test]
    fn absolute_paths_must_be_images_and_relative_paths_are_refused() {
        let fixture = Fixture::new();
        let host = fixture.host(FakeRunner::new());
        fixture.file("/snap/app/current/meta/gui/icon.png", "png");
        fixture.file("/etc/passwd", "root:x:0:0");
        fixture.file("/usr/share/pixmaps/x.png", "png");
        assert_eq!(
            icon_file(&host, "/snap/app/current/meta/gui/icon.png"),
            Some(PathBuf::from("/snap/app/current/meta/gui/icon.png"))
        );
        assert_eq!(icon_file(&host, "/etc/passwd"), None, "not an image");
        assert_eq!(icon_file(&host, "../pixmaps/x"), None);
        assert_eq!(icon_file(&host, "a/b"), None);
    }
}
