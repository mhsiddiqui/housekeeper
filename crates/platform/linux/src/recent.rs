//! The apps that opened a document, from the freedesktop list of recent documents (`recently-used.xbel`, decision
//! D74): each document's `<bookmark:application name exec modified count/>` records say which app registered it and
//! when. Only a sign that an app opened a document, never that it did not.

use housekeeper_core::text::parse_rfc3339;
use housekeeper_core::{Host, RecentApp};

use crate::xml::{attribute, unescape};

/// Every app in `$XDG_DATA_HOME/recently-used.xbel`, by name and command, with the latest time it opened a document and
/// how many it opened in all; none when the file is not there or cannot be read.
pub(crate) fn apps(host: &Host) -> Vec<RecentApp> {
    let Some(text) = host
        .read_optional(host.data_home().join("recently-used.xbel"))
        .ok()
        .flatten()
    else {
        return Vec::new();
    };
    let mut found: Vec<RecentApp> = Vec::new();
    for (at, _) in text.match_indices("<bookmark:application ") {
        let element = &text[at + "<bookmark:application".len()..];
        let Some(end) = element.find('>') else {
            continue;
        };
        let attributes = &element[..end];
        let (Some(name), Some(exec), Some(modified)) = (
            attribute(attributes, "name"),
            attribute(attributes, "exec"),
            attribute(attributes, "modified").and_then(parse_rfc3339),
        ) else {
            continue;
        };
        let count = attribute(attributes, "count")
            .and_then(|count| count.parse::<u64>().ok())
            .unwrap_or(1);
        let (name, exec) = (unescape(name), unescape(exec));
        match found.iter_mut().find(|app| app.name == name && app.exec == exec) {
            Some(app) => {
                app.last = app.last.max(modified);
                app.count += count;
            }
            None => found.push(RecentApp {
                name,
                exec,
                last: modified,
                count,
            }),
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    use super::*;

    #[test]
    fn each_app_is_one_entry_with_its_latest_time_and_all_its_documents() {
        let fixture = Fixture::new();
        fixture.file(
            &format!("{HOME}/.local/share/recently-used.xbel"),
            "<xbel><bookmark href=\"file:///a\"><bookmark:applications>\n\
             <bookmark:application name=\"gedit\" exec=\"&apos;gedit %u&apos;\" modified=\"2026-11-13T04:29:31.347713Z\" count=\"1\"/>\n\
             </bookmark:applications></bookmark>\n\
             <bookmark href=\"file:///b\"><bookmark:applications>\n\
             <bookmark:application name=\"gedit\" exec=\"&apos;gedit %u&apos;\" modified=\"2026-12-08T05:44:42.989490Z\" count=\"16\"/>\n\
             <bookmark:application name=\"baobab\" exec=\"&apos;baobab %u&apos;\" modified=\"not a date\" count=\"3\"/>\n\
             </bookmark:applications></bookmark></xbel>",
        );
        let host = fixture.host(FakeRunner::new());
        let found = apps(&host);

        assert_eq!(
            found,
            [RecentApp {
                name: "gedit".into(),
                exec: "'gedit %u'".into(),
                last: 1_796_708_682,
                count: 17,
            }],
            "an entry whose time cannot be read is left out"
        );
        assert!(
            apps(&Fixture::new().host(FakeRunner::new())).is_empty(),
            "no file, no apps"
        );
    }
}
