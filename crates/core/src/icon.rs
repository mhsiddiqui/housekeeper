//! App icons: for front ends that show pictures (the desktop app), the image file the platform finds for an icon name
//! (`Package::icon`, `Launcher::icon`), read through the host; and changing the icon an app's menu entry shows (D56).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::inventory::{Housekeeper, Selection};
use crate::model::Launcher;
use crate::remove::Step;

/// Icons larger than this are not read: an app icon is a few kilobytes, and a front end holds many at once.
pub const ICON_LIMIT: usize = 512 * 1024;

/// An icon's image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    /// `image/png` or `image/svg+xml`.
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
}

/// What an app's menu entry should show (D56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum IconChoice {
    /// The image file at `path` (logical, absolute): a PNG or an SVG.
    Image { path: PathBuf },
    /// The icon the app's own menu entry names, put back.
    Original,
}

/// How a launcher's icon would change: the steps, each run as the user, what blocks them and what to know.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconPlan {
    pub steps: Vec<Step>,
    pub blockers: Vec<String>,
    pub cautions: Vec<String>,
}

/// Changing the icon of one app's menu entry, planned for review (D56).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconReview {
    /// The app's `source:id`.
    pub item: String,
    /// The app's display name.
    pub title: String,
    /// The menu entry, as the scan found it.
    pub launcher: Launcher,
    pub choice: IconChoice,
    pub plan: IconPlan,
}

impl IconReview {
    /// Why it cannot be carried out: the plan is blocked, or has nothing to do.
    pub fn refusal(&self) -> Option<String> {
        if !self.plan.blockers.is_empty() {
            Some(format!("the plan is blocked: {}", self.plan.blockers.join("; ")))
        } else if self.plan.steps.is_empty() {
            Some("there is nothing to change".into())
        } else {
            None
        }
    }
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

    /// How the icon of `item`'s (`source:id`) menu entry `launcher` (its id) would become `choice`, from a fresh scan.
    /// `Err` when the app or the entry is not there, or the platform cannot change icons.
    pub fn plan_icon(&self, item: &str, launcher: &str, choice: IconChoice) -> Result<IconReview, String> {
        let scan = self.scan(&Selection::All);
        let package = scan
            .packages
            .iter()
            .find(|package| package.key() == item)
            .ok_or_else(|| format!("{item} is not installed"))?;
        let found = package
            .launchers
            .iter()
            .find(|found| found.id == launcher)
            .ok_or_else(|| format!("{} has no menu entry {launcher}", package.display_name()))?;
        let plan = self
            .platform
            .icon_plan(&self.host, found, &choice)
            .ok_or("this system has no way to change an app's menu icon")?;
        Ok(IconReview {
            item: package.key(),
            title: package.display_name().to_string(),
            launcher: found.clone(),
            choice,
            plan,
        })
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
