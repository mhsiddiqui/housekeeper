//! The header of a `.zsync` file (zsync 0.6), which apps published with update information put beside each build
//! (AppImages: `zsync|…`, `gh-releases-zsync|…`). Only the header is read: the build it describes is new when its
//! `SHA-1` differs from the installed file's, as AppImageUpdate decides (D61).

use housekeeper_core::{Fetched, Host, SourceError};

/// How much of a `.zsync` file is read: its header is a few hundred bytes; the block checksums after it can be
/// megabytes.
const HEADER_BYTES: u64 = 16 * 1024;

/// What a `.zsync` header says about the build it describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Header {
    /// The build's file name (`Filename:`).
    pub filename: Option<String>,
    /// Where the build is, relative to the `.zsync` file or absolute (`URL:`).
    pub url: Option<String>,
    /// The build's SHA-1, in hexadecimal (`SHA-1:`).
    pub sha1: String,
}

/// The `Key: value` lines before the first empty line; `None` without a `SHA-1`.
pub(crate) fn header(text: &str) -> Option<Header> {
    let mut filename = None;
    let mut url = None;
    let mut sha1 = None;
    for line in text.lines() {
        if line.is_empty() {
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = Some(value.trim().to_string()).filter(|value| !value.is_empty());
        match key.trim() {
            "Filename" => filename = value,
            "URL" => url = value,
            "SHA-1" => sha1 = value,
            _ => {}
        }
    }
    Some(Header {
        filename,
        url,
        sha1: sha1?,
    })
}

/// The header of the `.zsync` file at `url`; `None` when there is no such file.
pub(crate) fn fetch(host: &Host, url: &str) -> Result<Option<Header>, SourceError> {
    let Fetched::Found(text) = host.fetch_start(url, HEADER_BYTES)? else {
        return Ok(None);
    };
    header(&text)
        .map(Some)
        .ok_or_else(|| SourceError::parse(url, "no SHA-1 in its zsync header"))
}

/// Where the build a `.zsync` file at `zsync_url` describes is: its `URL`, resolved against the `.zsync` file's
/// address when relative, else its `Filename` there, else the `.zsync` address without `.zsync`.
pub(crate) fn file_url(zsync_url: &str, header: &Header) -> String {
    let base = zsync_url.rsplit_once('/').map_or(zsync_url, |(base, _)| base);
    match header.url.as_deref().or(header.filename.as_deref()) {
        Some(url) if url.starts_with("https://") || url.starts_with("http://") => url.to_string(),
        Some(relative) => format!("{base}/{}", relative.trim_start_matches("./")),
        None => zsync_url.strip_suffix(".zsync").unwrap_or(zsync_url).to_string(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The header of AppImageUpdate's `.zsync` file, as zsyncmake writes it; binary block checksums follow.
    pub(crate) const HEADER: &str = "zsync: 0.6.2\nFilename: AppImageUpdate-x86_64.AppImage\nMTime: Wed, 25 Dec 2024 \
        12:00:00 +0000\nBlocksize: 2048\nLength: 7712936\nHash-Lengths: 2,2,5\nURL: AppImageUpdate-x86_64.AppImage\n\
        SHA-1: 4e1243bd22c66e76c2ba9eddc1f91394e57f9f83\n\n\u{1}\u{2}binary";

    #[test]
    fn the_header_names_the_build_and_where_it_is() {
        let parsed = header(HEADER).unwrap();
        assert_eq!(parsed.sha1, "4e1243bd22c66e76c2ba9eddc1f91394e57f9f83");
        assert_eq!(parsed.filename.as_deref(), Some("AppImageUpdate-x86_64.AppImage"));
        let zsync = "https://github.com/AppImageCommunity/AppImageUpdate/releases/download/continuous/\
            AppImageUpdate-x86_64.AppImage.zsync";
        assert_eq!(
            file_url(zsync, &parsed),
            "https://github.com/AppImageCommunity/AppImageUpdate/releases/download/continuous/\
            AppImageUpdate-x86_64.AppImage"
        );
        assert_eq!(header("zsync: 0.6.2\nFilename: x\n\n"), None);
    }
}
