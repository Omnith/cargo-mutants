//! Read a diff on both sides: the lines it deletes from the base and the lines it inserts
//! at the head, for every file it names.

use std::collections::BTreeSet;

use camino::{Utf8Path, Utf8PathBuf};

use super::FullInput;
use crate::in_diff::{DiffFilterError, mismatched_line};

/// The lines one file's diff changes, read on both sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileChange {
    /// Its path at the head, or at the base for a deleted file, from the tree root.
    pub path: Utf8PathBuf,
    /// Its path at the base, or `None` for an added file. It differs from `path` for a
    /// rename.
    pub base_path: Option<Utf8PathBuf>,
    /// Lines of the base that the diff deletes or replaces, from 1.
    pub base_lines: BTreeSet<usize>,
    /// Lines of the head that the diff inserts, from 1.
    pub head_lines: BTreeSet<usize>,
    /// The patch has no hunks, as for a binary file, a mode change or a rename, so
    /// which lines changed is unknown.
    pub whole_file: bool,
}

/// Every file a diff names, Rust or not, whether or not it holds a mutant.
///
/// `--in-diff` keeps only the head side of `.rs` files that hold a mutant (design
/// Measured 3). This keeps everything, because a deleted line, a test file and a data
/// file can each change what a test checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Changes {
    pub files: Vec<FileChange>,
    /// Each file's patch, in the order of `files`.
    patches: Vec<Patch>,
}

/// One file's hunks, owned, so that `Changes` does not borrow the diff text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Patch {
    /// The file is deleted at the head.
    deleted: bool,
    hunks: Vec<Hunk>,
}

impl Changes {
    /// Parse a unified diff, as `git diff` writes it.
    pub(crate) fn parse(diff_text: &str) -> Result<Changes, DiffFilterError> {
        let parsed = flickzeug::patch_from_str(diff_text)
            .map_err(|err| DiffFilterError::InvalidDiff(err.to_string()))?;
        let mut files = Vec::with_capacity(parsed.len());
        let mut patches = Vec::with_capacity(parsed.len());
        for diff in &parsed {
            let base_path = diff.original().and_then(|name| patch_path(name, "a"));
            let head_path = diff.modified().and_then(|name| patch_path(name, "b"));
            let deleted = head_path.is_none();
            let Some(path) = head_path.or_else(|| base_path.clone()) else {
                return Err(DiffFilterError::InvalidDiff(
                    "a patch names no file on either side".to_owned(),
                ));
            };
            let hunks = diff.hunks().iter().map(Hunk::from).collect::<Vec<_>>();
            let mut base_lines = BTreeSet::new();
            let mut head_lines = BTreeSet::new();
            for hunk in &hunks {
                base_lines.extend(hunk.deleted_base_lines());
                head_lines.extend(hunk.inserted_head_lines());
            }
            files.push(FileChange {
                path,
                base_path,
                base_lines,
                head_lines,
                whole_file: hunks.is_empty(),
            });
            patches.push(Patch { deleted, hunks });
        }
        Ok(Changes { files, patches })
    }

    /// The base line of a head line, or `None` when the diff inserted it.
    pub(crate) fn base_line(&self, path: &Utf8Path, head_line: usize) -> Option<usize> {
        let Some(hunks) = self.patch(path).map(|p| &p.hunks) else {
            return Some(head_line);
        };
        // The next base line and head line after the hunks walked so far.
        let (mut base, mut head) = (1, 1);
        for hunk in hunks {
            let (hunk_base, hunk_head) = (hunk.base_first() + 1, hunk.head_first() + 1);
            if head_line < hunk_head {
                break;
            }
            (base, head) = (hunk_base, hunk_head);
            for line in &hunk.lines {
                match line {
                    HunkLine::Context(_) => {
                        if head == head_line {
                            return Some(base);
                        }
                        base += 1;
                        head += 1;
                    }
                    HunkLine::Insert(_) => {
                        if head == head_line {
                            return None;
                        }
                        head += 1;
                    }
                    HunkLine::Delete(_) => base += 1,
                }
            }
        }
        (head_line + base).checked_sub(head)
    }

    /// The base lines the diff deleted in the run of changed lines that inserted
    /// `head_line`: what the line replaced. Empty for a line the diff did not insert.
    pub(crate) fn replaced(&self, path: &Utf8Path, head_line: usize) -> Vec<usize> {
        let Some(hunks) = self.patch(path).map(|p| &p.hunks) else {
            return Vec::new();
        };
        for hunk in hunks {
            let (mut base, mut head) = (hunk.base_first() + 1, hunk.head_first() + 1);
            let mut deleted = Vec::new();
            let mut inserted_it = false;
            for line in &hunk.lines {
                match line {
                    HunkLine::Context(_) if inserted_it => return deleted,
                    HunkLine::Context(_) => {
                        deleted.clear();
                        base += 1;
                        head += 1;
                    }
                    HunkLine::Insert(_) => {
                        inserted_it |= head == head_line;
                        head += 1;
                    }
                    HunkLine::Delete(_) => {
                        deleted.push(base);
                        base += 1;
                    }
                }
            }
            if inserted_it {
                return deleted;
            }
        }
        Vec::new()
    }

    /// The text of `path` at the base: its head text with each hunk's head lines replaced
    /// by its base lines, at the hunk's stated head range.
    ///
    /// A file the diff does not name is its head text. `head_text` is `None` for a file
    /// the head does not hold, such as a deleted file.
    ///
    /// # Errors
    ///
    /// `FullInput::BaseText` for a `.rs` patch with no hunks, whose base is unknown, and
    /// for a hunk whose head lines differ from the head text at its stated range. A hunk
    /// is never searched for at another place.
    pub(crate) fn base_text(
        &self,
        path: &Utf8Path,
        head_text: Option<&str>,
    ) -> Result<String, FullInput> {
        let head_text = head_text.unwrap_or_default();
        let Some(hunks) = self.patch(path).map(|p| &p.hunks) else {
            return Ok(head_text.to_owned());
        };
        let unknown = || FullInput::BaseText {
            file: path.to_string(),
        };
        if hunks.is_empty() {
            return if path.extension() == Some("rs") {
                Err(unknown())
            } else {
                Ok(head_text.to_owned())
            };
        }
        let with_ends = head_text.split_inclusive('\n').collect::<Vec<_>>();
        let head = head_text.lines().collect::<Vec<_>>();
        let mut base = String::with_capacity(head_text.len());
        // The index of the first head line no hunk has replaced yet.
        let mut next = 0;
        for hunk in hunks {
            let first = hunk.head_first();
            let after = first + hunk.head_len();
            if first < next || after > head.len() || hunk.mismatch(&head).is_some() {
                return Err(unknown());
            }
            base.extend(with_ends[next..first].iter().copied());
            base.extend(hunk.base_side());
            next = after;
        }
        base.extend(with_ends[next..].iter().copied());
        Ok(base)
    }

    /// Check that the head side of every file the diff names matches the tree, line by
    /// line at each hunk's stated head range. `read` gives a file's text at the head.
    ///
    /// # Errors
    ///
    /// `DiffFilterError::MismatchedDiff`, as `--in-diff` fails on a mismatched diff.
    pub(crate) fn check_head(
        &self,
        read: impl Fn(&Utf8Path) -> Option<String>,
    ) -> Result<(), DiffFilterError> {
        for (file, patch) in self.files.iter().zip(&self.patches) {
            if patch.deleted || patch.hunks.is_empty() {
                continue;
            }
            let Some(text) = read(&file.path) else {
                return Err(DiffFilterError::MismatchedDiff(format!(
                    "Diff changes {path}, which is not in the source tree",
                    path = file.path
                )));
            };
            let head = text.lines().collect::<Vec<_>>();
            if let Some((line, diff_content, source_content)) =
                patch.hunks.iter().find_map(|hunk| hunk.mismatch(&head))
            {
                return Err(DiffFilterError::MismatchedDiff(mismatched_line(
                    &file.path,
                    line,
                    diff_content,
                    source_content,
                )));
            }
        }
        Ok(())
    }

    /// The patch of the file at `path`, its head path or a deleted file's base path.
    fn patch(&self, path: &Utf8Path) -> Option<&Patch> {
        let index = self.files.iter().position(|file| file.path == path)?;
        Some(&self.patches[index])
    }
}

/// A patch's path, without the `prefix` that `git diff` adds, or `None` for `/dev/null`.
fn patch_path(name: &str, prefix: &str) -> Option<Utf8PathBuf> {
    if name == "/dev/null" {
        return None;
    }
    let path = Utf8Path::new(name);
    Some(path.strip_prefix(prefix).unwrap_or(path).to_owned())
}

/// One hunk, with each line's text and its line ending.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hunk {
    /// The hunk header's base range: its first line from 1, or the line before an empty
    /// range.
    base_start: usize,
    base_len: usize,
    /// The hunk header's head range, read the same way.
    head_start: usize,
    head_len: usize,
    lines: Vec<HunkLine>,
}

/// A line of a hunk: its text, then its line ending if it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HunkLine {
    Context(String),
    Delete(String),
    Insert(String),
}

impl HunkLine {
    /// The line with its line ending.
    fn text(&self) -> &str {
        match self {
            HunkLine::Context(text) | HunkLine::Delete(text) | HunkLine::Insert(text) => text,
        }
    }
}

impl From<&flickzeug::Hunk<'_, str>> for Hunk {
    fn from(hunk: &flickzeug::Hunk<'_, str>) -> Self {
        let owned = |(text, end): (&str, Option<flickzeug::LineEnd>)| {
            let end: &str = end.map(Into::into).unwrap_or_default();
            format!("{text}{end}")
        };
        let lines = hunk
            .lines()
            .iter()
            .map(|line| match *line {
                flickzeug::Line::Context(l) => HunkLine::Context(owned(l)),
                flickzeug::Line::Delete(l) => HunkLine::Delete(owned(l)),
                flickzeug::Line::Insert(l) => HunkLine::Insert(owned(l)),
            })
            .collect();
        Hunk {
            base_start: hunk.old_range().start(),
            base_len: hunk.old_range().len(),
            head_start: hunk.new_range().start(),
            head_len: hunk.new_range().len(),
            lines,
        }
    }
}

impl Hunk {
    /// The index from 0 of the hunk's first base line, or of the line after an empty
    /// range.
    fn base_first(&self) -> usize {
        first_index(self.base_start, self.base_len)
    }

    /// The index from 0 of the hunk's first head line, or of the line after an empty
    /// range.
    fn head_first(&self) -> usize {
        first_index(self.head_start, self.head_len)
    }

    fn head_len(&self) -> usize {
        self.head_len
    }

    /// The base lines it deletes, from 1.
    fn deleted_base_lines(&self) -> impl Iterator<Item = usize> + '_ {
        self.base_side_numbered()
            .filter(|(_, line)| matches!(line, HunkLine::Delete(_)))
            .map(|(number, _)| number)
    }

    /// The head lines it inserts, from 1.
    fn inserted_head_lines(&self) -> impl Iterator<Item = usize> + '_ {
        let first = self.head_first() + 1;
        self.lines
            .iter()
            .filter(|line| !matches!(line, HunkLine::Delete(_)))
            .zip(first..)
            .filter(|(line, _)| matches!(line, HunkLine::Insert(_)))
            .map(|(_, number)| number)
    }

    /// Its base side, each line with its number from 1.
    fn base_side_numbered(&self) -> impl Iterator<Item = (usize, &HunkLine)> {
        let first = self.base_first() + 1;
        (first..).zip(
            self.lines
                .iter()
                .filter(|line| !matches!(line, HunkLine::Insert(_))),
        )
    }

    /// Its base side's text, line endings included.
    fn base_side(&self) -> impl Iterator<Item = &str> {
        self.base_side_numbered().map(|(_, line)| line.text())
    }

    /// The first of its head lines that differs from `head` at its stated range: the line
    /// number from 1, the diff's text and the tree's. A line past the end of `head` is
    /// empty, as `--in-diff` reads it.
    fn mismatch<'h>(&'h self, head: &[&'h str]) -> Option<(usize, &'h str, &'h str)> {
        self.lines
            .iter()
            .filter(|line| !matches!(line, HunkLine::Delete(_)))
            .zip(self.head_first()..)
            .map(|(line, index)| {
                let diff_content = line.text().trim_end_matches(['\n', '\r']);
                let source_content = head.get(index).copied().unwrap_or_default();
                (index + 1, diff_content, source_content)
            })
            .find(|(_, diff_content, source_content)| diff_content != source_content)
    }
}

/// The index from 0 of a range's first line, from its hunk header's `start` and `len`.
///
/// A unified diff numbers an empty range by the line before it, so its first line is the
/// one after `start`.
fn first_index(start: usize, len: usize) -> usize {
    if len == 0 {
        start
    } else {
        start.saturating_sub(1)
    }
}

#[cfg(test)]
mod test {
    use indoc::indoc;
    use itertools::Itertools;

    use super::*;
    use crate::scope::test_util::unified;

    #[test]
    fn changes_read_deleted_base_lines_and_inserted_head_lines_from_each_hunk() {
        let diff = indoc! {"
            --- a/src/lib.rs
            +++ b/src/lib.rs
            @@ -1,4 +1,5 @@
             fn a() {}
            -fn b() {}
            +fn b2() {}
            +fn b3() {}
             fn c() {}
             fn d() {}
        "};
        let changes = Changes::parse(diff).unwrap();
        let file = &changes.files[0];
        assert_eq!(file.path, "src/lib.rs");
        assert_eq!(file.base_lines, BTreeSet::from([2]));
        assert_eq!(file.head_lines, BTreeSet::from([2, 3]));
        assert!(!file.whole_file);
    }

    #[test]
    fn changes_keep_files_that_are_not_rust_and_patches_without_hunks() {
        let diff = indoc! {"
            diff --git a/data/greeting.txt b/data/greeting.txt
            --- a/data/greeting.txt
            +++ b/data/greeting.txt
            @@ -1 +1 @@
            -hello
            +hi
            diff --git a/data/logo.png b/data/logo.png
            index 1111111..2222222 100644
            Binary files a/data/logo.png and b/data/logo.png differ
            diff --git a/src/lib.rs b/src/lib.rs
            --- a/src/lib.rs
            +++ b/src/lib.rs
            @@ -1 +1 @@
            -pub fn a() -> u32 { 1 }
            +pub fn a() -> u32 { 2 }
        "};
        let changes = Changes::parse(diff).unwrap();
        let files = changes
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.whole_file, f.base_lines.len()))
            .collect_vec();
        assert_eq!(
            files,
            [
                ("data/greeting.txt", false, 1),
                ("data/logo.png", true, 0),
                ("src/lib.rs", false, 1),
            ]
        );
    }

    #[test]
    fn an_inserted_line_replaced_the_base_lines_its_run_of_changes_deleted() {
        let diff = indoc! {"
            --- a/src/lib.rs
            +++ b/src/lib.rs
            @@ -1,6 +1,7 @@
             fn a() {}
            -fn b() {}
            -fn c() {}
            +fn b2() {}
            +fn c2() {}
             fn d() {}
            -fn e() {}
            +fn e2() {}
            +fn e3() {}
             fn f() {}
        "};
        let changes = Changes::parse(diff).unwrap();
        let replaced = |line| changes.replaced(Utf8Path::new("src/lib.rs"), line);
        for (head_line, base_lines) in [
            (1, &[][..]),
            (2, &[2, 3]),
            (3, &[2, 3]),
            (4, &[]),
            (5, &[5]),
            (6, &[5]),
            (7, &[]),
        ] {
            assert_eq!(replaced(head_line), base_lines, "head line {head_line}");
        }
        assert_eq!(
            changes.replaced(Utf8Path::new("src/other.rs"), 2),
            [] as [usize; 0]
        );
    }

    #[test]
    fn base_text_is_the_head_text_with_the_diff_reversed() {
        let base = "fn a() {}\nfn b() {}\nfn c() {}\n";
        let head = "fn a() {}\nfn b2() {}\nfn b3() {}\nfn c() {}\n";
        let changes = Changes::parse(&unified("src/lib.rs", base, head)).unwrap();
        let path = Utf8Path::new("src/lib.rs");
        assert_eq!(changes.base_text(path, Some(head)).unwrap(), base);
        assert_eq!(changes.base_line(path, 4), Some(3));
        assert_eq!(changes.base_line(path, 2), None);
        let deleted = indoc! {"
            diff --git a/src/gone.rs b/src/gone.rs
            deleted file mode 100644
            --- a/src/gone.rs
            +++ /dev/null
            @@ -1,2 +0,0 @@
            -pub fn g() -> u32 { 1 }
            -pub fn h() -> u32 { 2 }
        "};
        let changes = Changes::parse(deleted).unwrap();
        assert_eq!(changes.files[0].path, "src/gone.rs");
        assert_eq!(changes.files[0].base_lines, BTreeSet::from([1, 2]));
        assert_eq!(
            changes
                .base_text(Utf8Path::new("src/gone.rs"), None)
                .unwrap(),
            "pub fn g() -> u32 { 1 }\npub fn h() -> u32 { 2 }\n"
        );
    }

    #[test]
    fn check_head_refuses_a_diff_whose_head_side_differs_from_a_file_that_is_not_rust() {
        let diff = format!(
            "{}{}",
            unified("data/greeting.txt", "hello\n", "hi\n"),
            unified("src/lib.rs", "fn a() {}\n", "fn b() {}\n")
        );
        let changes = Changes::parse(&diff).unwrap();
        let tree = |greeting: &'static str| {
            move |path: &Utf8Path| match path.as_str() {
                "data/greeting.txt" => Some(greeting.to_owned()),
                "src/lib.rs" => Some("fn b() {}\n".to_owned()),
                _ => None,
            }
        };
        assert_eq!(changes.check_head(tree("hi\n")), Ok(()));
        assert!(matches!(
            changes.check_head(tree("hey\n")),
            Err(DiffFilterError::MismatchedDiff(_))
        ));
    }

    #[test]
    fn a_rename_keeps_its_base_path_and_a_reverse_that_needs_fuzz_is_base_text() {
        let renamed = indoc! {"
            diff --git a/src/old.rs b/src/new.rs
            similarity index 80%
            rename from src/old.rs
            rename to src/new.rs
            --- a/src/old.rs
            +++ b/src/new.rs
            @@ -1,3 +1,3 @@
             fn a() {}
            -fn b() {}
            +fn b2() {}
             fn c() {}
        "};
        let changes = Changes::parse(renamed).unwrap();
        let path = Utf8Path::new("src/new.rs");
        assert_eq!(changes.files[0].path, path);
        assert_eq!(
            changes.files[0].base_path.as_deref(),
            Some(Utf8Path::new("src/old.rs"))
        );
        let head = "fn a() {}\nfn b2() {}\nfn c() {}\n";
        assert_eq!(
            changes.base_text(path, Some(head)).unwrap(),
            "fn a() {}\nfn b() {}\nfn c() {}\n"
        );
        // The context line `fn c() {}` no longer matches. The default fuzz of 2 would apply it.
        let stale = "fn a() {}\nfn b2() {}\nfn c2() {}\n";
        // The hunk's lines are one line below their stated range. A search would find them.
        let shifted = "fn z() {}\nfn a() {}\nfn b2() {}\nfn c() {}\n";
        for head in [stale, shifted] {
            assert!(
                matches!(
                    changes.base_text(path, Some(head)),
                    Err(FullInput::BaseText { .. })
                ),
                "{head:?}"
            );
        }
    }
}
