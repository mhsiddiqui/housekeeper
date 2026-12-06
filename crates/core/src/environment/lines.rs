//! What a line of a startup file does with an item's folder, and whether it can be taken out on its own (decision
//! D66): a removal offers the lines an item added, and takes out the ones that only point at it.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::script::{Action, Parsed, Piece, Word};
use super::{OLD_PATH, Sets, Syntax, parse_as, path_change};

/// What a line does with an item, when that is all it does (D66).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LineUse {
    /// Puts folders inside the item's on `PATH`.
    Path,
    /// Sets a variable to the item's folder or a path inside it.
    Variable { name: String },
    /// Loads a file inside the item's folder.
    Source,
    /// The item's installer added it, as its recipe says.
    Installer,
}

/// A startup file, read once to tell what each of its lines does.
pub(crate) struct StartupText {
    parsed: Parsed,
}

impl StartupText {
    pub(crate) fn new(text: &str, syntax: Syntax) -> Self {
        Self {
            parsed: parse_as(text, syntax),
        }
    }

    /// Why line `number` (1-based) cannot be taken out on its own; `None` when it can.
    pub(crate) fn tied(&self, number: usize) -> Option<&'static str> {
        self.parsed.tied.contains(&number).then_some(
            "it is part of a block (`if`, `case`, a loop or a function) or of a command over several lines, which \
             taking it out alone could break",
        )
    }

    /// What line `number` does with `folder`, when that is all it does: one statement that puts folders inside it on
    /// `PATH`, sets a variable to a path inside it, or loads a file inside it, written with nothing but `$HOME`, `~`
    /// and `$PATH` besides the paths.
    pub(crate) fn use_of(&self, number: usize, folder: &Path, home: &Path) -> Option<LineUse> {
        let mut statements = self
            .parsed
            .statements
            .iter()
            .filter(|statement| statement.line == number);
        let statement = statements.next()?;
        if statements.next().is_some() || statement.in_function {
            return None;
        }
        let home = home.to_string_lossy();
        let inside = |path: &str| Path::new(path).starts_with(folder);
        match &statement.action {
            Action::Set { name, value, .. } if name == "PATH" => {
                let parts: Option<Vec<String>> = value.iter().map(|word| resolve(word, &home)).collect();
                match path_change(&parts?.join(":"))? {
                    Sets::Path {
                        before,
                        after,
                        replaces: false,
                    } if !before.is_empty() || !after.is_empty() => before
                        .iter()
                        .chain(&after)
                        .all(|path| path.starts_with(folder))
                        .then_some(LineUse::Path),
                    _ => None,
                }
            }
            Action::Set { name, value, .. } => match value.as_slice() {
                [word] => resolve(word, &home)
                    .filter(|path| inside(path))
                    .map(|_| LineUse::Variable { name: name.clone() }),
                _ => None,
            },
            Action::AddPath { folders, .. } => {
                let all = !folders.is_empty()
                    && folders
                        .iter()
                        .all(|word| resolve(word, &home).is_some_and(|path| inside(&path)));
                all.then_some(LineUse::Path)
            }
            Action::Source(word) => resolve(word, &home)
                .filter(|path| inside(path))
                .map(|_| LineUse::Source),
            _ => None,
        }
    }
}

/// A word's value when it names nothing but `$HOME` (or `~`) and `$PATH`, which stands for what `PATH` held.
fn resolve(word: &Word, home: &str) -> Option<String> {
    let mut out = String::new();
    for piece in word {
        match piece {
            Piece::Text(text) | Piece::Quoted(text) => out.push_str(text),
            Piece::Home => out.push_str(home),
            Piece::Var(name) if name == "HOME" => out.push_str(home),
            Piece::Var(name) if name == "PATH" => out.push_str(OLD_PATH),
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/home/u";

    fn uses(text: &str, syntax: Syntax) -> Vec<(Option<LineUse>, bool)> {
        let startup = StartupText::new(text, syntax);
        (1..=text.lines().count())
            .map(|number| {
                (
                    startup.use_of(number, Path::new("/home/u/.bun"), Path::new(HOME)),
                    startup.tied(number).is_some(),
                )
            })
            .collect()
    }

    #[test]
    fn a_line_only_pointing_at_the_folder_says_how_and_one_doing_more_does_not() {
        let found = uses(
            "export BUN_INSTALL=\"$HOME/.bun\"\n\
             export PATH=\"$HOME/.bun/bin:$PATH\"\n\
             [ -s \"$HOME/.bun/_bun\" ] && source \"$HOME/.bun/_bun\"\n\
             export PATH=\"$HOME/.bun/bin:$HOME/go/bin:$PATH\"\n\
             export PATH=\"$BUN_INSTALL/bin:$PATH\"\n\
             alias b=~/.bun/bin/bun\n\
             export BUNNY=\"$HOME/.bunny\"\n\
             # bun lives in ~/.bun\n",
            Syntax::Sh,
        );
        let variable = Some(LineUse::Variable {
            name: "BUN_INSTALL".into(),
        });
        assert_eq!(
            found,
            [
                (variable, false),
                (Some(LineUse::Path), false),
                (Some(LineUse::Source), false),
                (None, false),
                (None, false),
                (None, false),
                (None, false),
                (None, false),
            ]
        );
    }

    #[test]
    fn lines_in_a_block_or_going_on_over_others_are_tied_and_a_whole_block_on_one_line_is_not() {
        let found: Vec<bool> = uses(
            "if [ -d \"$HOME/.bun\" ]; then\n\
             \x20 export PATH=\"$HOME/.bun/bin:$PATH\"\n\
             fi\n\
             if [ -d ~/.bun ]; then PATH=~/.bun/bin:$PATH; fi\n\
             [ -d ~/.bun ] &&\n\
             \x20 export PATH=~/.bun/bin:$PATH\n\
             export PATH=~/.bun/bin:\\\n\
             $PATH\n\
             cat <<EOF\n\
             ~/.bun\n\
             EOF\n\
             export DONE=1\n",
            Syntax::Sh,
        )
        .into_iter()
        .map(|(_, tied)| tied)
        .collect();
        assert_eq!(
            found,
            [true, true, true, false, true, true, true, true, true, true, true, false]
        );
    }

    #[test]
    fn fish_and_environment_d_lines_say_how_they_use_the_folder() {
        let fish = uses(
            "fish_add_path ~/.bun/bin\nset -gx BUN_INSTALL ~/.bun\nset -gx PATH ~/.bun/bin $PATH\n",
            Syntax::Fish,
        );
        let variable = Some(LineUse::Variable {
            name: "BUN_INSTALL".into(),
        });
        assert_eq!(
            fish,
            [
                (Some(LineUse::Path), false),
                (variable, false),
                (Some(LineUse::Path), false)
            ]
        );
        let menu = uses("PATH=/home/u/.bun/bin:${PATH}\n", Syntax::ExpandedAssignments);
        assert_eq!(menu, [(Some(LineUse::Path), false)]);
    }
}
