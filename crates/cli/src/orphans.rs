//! `housekeeper orphans`: packages nothing needs any more, as each package manager says (plan 10.4, D70).

use std::io::{self, Write};

use housekeeper_core::{OrphanSet, Orphans};

use crate::show::step_text;
use crate::table::human_size;

/// Each source's orphans with what removing them takes; what to do with them goes to `err`.
pub fn render(orphans: &Orphans, out: &mut impl Write, err: &mut impl Write) -> io::Result<()> {
    if orphans.sets.is_empty() {
        writeln!(out, "No package manager lists a package nothing needs any more.")?;
    }
    for (index, set) in orphans.sets.iter().enumerate() {
        if index > 0 {
            writeln!(out)?;
        }
        writeln!(out, "{}", headline(set))?;
        for package in &set.packages {
            let version = package.version.as_deref().unwrap_or("");
            let size = package.size_bytes.map_or_else(String::new, human_size);
            writeln!(out, "  {}  {version}  {size}", package.name)?;
        }
        for kept in &set.kept {
            writeln!(out, "  kept: {} ({})", kept.name, kept.why)?;
        }
        for blocker in &set.plan.blockers {
            writeln!(out, "  blocked: {blocker}")?;
        }
        for step in &set.plan.steps {
            writeln!(out, "  would: {}", step_text(step))?;
        }
    }
    if !orphans.sets.is_empty() {
        writeln!(
            err,
            "\n`housekeeper orphans --remove` removes every package listed, after showing what it will run and asking. \
             To keep one, mark it as installed on purpose with its package manager first."
        )?;
    }
    for warning in &orphans.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(())
}

/// `apt: 5 packages nothing needs any more, 120.5 MB (`apt-get --simulate autoremove`)`.
fn headline(set: &OrphanSet) -> String {
    let size = set
        .bytes()
        .map_or_else(String::new, |bytes| format!(", {}", human_size(bytes)));
    format!(
        "{}: {} nothing needs any more{size} ({})",
        set.label,
        crate::count(set.packages.len(), "package"),
        set.by
    )
}

#[cfg(test)]
mod tests {
    use housekeeper_core::{Kept, Orphan, RemovalPlan, SourceId, Step, Tier};

    use super::*;

    #[test]
    fn each_source_lists_its_packages_what_was_kept_and_what_would_run() {
        let plan = RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::remove_packages(
                "apt",
                vec!["libold1".into()],
                vec!["apt-get".into(), "remove".into(), "--yes".into(), "libold1".into()],
            )],
        )
        .blocked("it would also remove vim, which is not listed as an orphan");
        let orphans = Orphans {
            sets: vec![OrphanSet {
                source: SourceId::new("dpkg"),
                label: "dpkg".into(),
                by: "`apt-get --simulate autoremove`".into(),
                packages: vec![Orphan {
                    key: "dpkg:libold1".into(),
                    name: "libold1".into(),
                    version: Some("1.0".into()),
                    size_bytes: Some(2_000_000),
                }],
                kept: vec![Kept {
                    key: "dpkg:linux-image".into(),
                    name: "linux-image".into(),
                    why: "the running kernel".into(),
                }],
                plan,
            }],
            warnings: Vec::new(),
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        render(&orphans, &mut out, &mut err).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.starts_with("dpkg: 1 package nothing needs any more, 2.0 MB (`apt-get --simulate autoremove`)\n"),
            "{out}"
        );
        assert!(out.contains("  libold1  1.0  2.0 MB\n"), "{out}");
        assert!(out.contains("  kept: linux-image (the running kernel)\n"), "{out}");
        assert!(
            out.contains("  blocked: it would also remove vim, which is not listed as an orphan\n"),
            "{out}"
        );
        assert!(
            out.contains("  would: as root, by Housekeeper's helper: apt-get remove --yes libold1\n"),
            "{out}"
        );
    }
}
