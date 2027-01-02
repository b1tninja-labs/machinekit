//! A differencing-disk chain of VHDX and AVHDX files, checked over `vhdkit` (Cargo feature `vhdx`).
//!
//! The caller supplies every file, the leaf first and then each parent, nearest first. Nothing here opens a file or a
//! path: the paths a child's parent locator records are only text, shown in messages and compared with the file names
//! of the supplied files. A link is judged by GUID, as [MS-VHDX] 2.6.2.6.3 requires: the `DataWriteGuid` in the
//! parent's header must be the child's `parent_linkage` or `parent_linkage2`. The images are only read; a pending log
//! is replayed in memory.
//!
//! Files that share a `DataWriteGuid` cannot be told apart by it (a child that was never written to can have its
//! parent's, as `vhdkit` observed of files Windows wrote). Between such files the recorded file name decides, and
//! when it does not, the order given is taken and a [`Note::Ambiguous`] says so.

use std::cell::Cell;
use std::fmt::Write as _;

use machinekit_core::{Error, Limits};
use vhdkit::disk::{OpenOptions, ParentOpener};
use vhdkit::log::ReplayLimits;
use vhdkit::parent::{Candidate, VhdxParent};

pub use vhdkit::disk::Image;
pub use vhdkit::{ByteSource, Error as VhdxError, Guid};

/// The most characters of one recorded path or name put into a message.
const SHOWN_CHARS: usize = 260;

/// One file of a chain, as the caller supplies it.
#[derive(Debug)]
pub struct ChainFile<S> {
    /// What the caller calls the file, usually its path. Used in messages and, as a file name, to tell apart files
    /// with the same GUID. It is never opened.
    pub name: String,
    /// The bytes of the file.
    pub source: S,
}

/// What one file says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFacts {
    /// The size of the virtual disk in bytes.
    pub virtual_size: u64,
    /// The logical sector size in bytes.
    pub logical_sector_size: u32,
    /// The Virtual Disk ID.
    pub virtual_disk_id: Guid,
    /// The header's `DataWriteGuid`.
    pub data_write_guid: Guid,
    /// The header's `FileWriteGuid`.
    pub file_write_guid: Guid,
    /// Whether a pending log was replayed in memory to read these values.
    pub log_replayed: bool,
    /// The parent locator of a differencing file.
    pub parent: Option<VhdxParent>,
}

/// One supplied file and what could be read from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileReport {
    /// The caller's name for the file.
    pub name: String,
    /// The facts, or why `vhdkit` refused the file.
    pub facts: Result<FileFacts, VhdxError>,
}

/// Something that stops the supplied files from being the leaf's chain. Numbers are positions in the supplied list,
/// the leaf being 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The file could not be read as a VHDX.
    Unreadable {
        /// The file.
        file: usize,
        /// Why.
        error: VhdxError,
    },
    /// No supplied file is the parent of `child`.
    Missing {
        /// The differencing file.
        child: usize,
    },
    /// The parent of `child` is the file at `found`, which is not the next one.
    Reordered {
        /// The differencing file.
        child: usize,
        /// Where its parent is.
        found: usize,
    },
    /// The file after `child` is not its parent, and no other supplied file is.
    Mismatch {
        /// The differencing file.
        child: usize,
        /// The file that does not match.
        parent: usize,
    },
    /// The linkage of `child` names one of its own descendants.
    Loop {
        /// The differencing file.
        child: usize,
        /// The descendant it names.
        back_to: usize,
    },
    /// The logical sector sizes differ, which 2.6.2.4 forbids.
    SectorSize {
        /// The differencing file.
        child: usize,
        /// Its parent.
        parent: usize,
    },
    /// Two supplied files have the same `FileWriteGuid`: the same file, or a copy of it.
    SameFile {
        /// The first of the two.
        first: usize,
        /// The second.
        second: usize,
    },
    /// The file follows a file with no parent and no link leads to it.
    NotInChain {
        /// The file.
        file: usize,
    },
}

/// Something to tell the user that does not break the chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// Another supplied file matches the linkage of `child` too, and the file names do not decide.
    Ambiguous {
        /// The differencing file.
        child: usize,
        /// The parent taken, the next in the order given.
        parent: usize,
    },
    /// The GUIDs match, but none of the recorded paths ends in the parent's file name.
    NameDiffers {
        /// The differencing file.
        child: usize,
        /// Its parent.
        parent: usize,
    },
    /// The Virtual Disk IDs differ, although 2.6.1.2 copies that item into a new differencing file.
    DiskId {
        /// The differencing file.
        child: usize,
        /// Its parent.
        parent: usize,
    },
    /// The virtual disk sizes differ, although 2.6.1.2 copies that item into a new differencing file.
    VirtualSize {
        /// The differencing file.
        child: usize,
        /// Its parent.
        parent: usize,
    },
    /// A pending log of `file` was replayed in memory. The file is unchanged.
    LogReplayed {
        /// The file.
        file: usize,
    },
}

/// The result of [`check`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// One entry per supplied file, in the order given.
    pub files: Vec<FileReport>,
    /// For each file, whether the next one is its verified parent.
    pub linked: Vec<bool>,
    /// Every problem found, not only the first.
    pub problems: Vec<Problem>,
    /// Remarks that do not break the chain.
    pub notes: Vec<Note>,
}

impl Report {
    /// Whether the supplied files are the leaf's whole chain, in order, down to a file with no parent.
    #[must_use]
    pub fn is_intact(&self) -> bool {
        self.problems.is_empty()
    }

    /// One line describing `problem`, with files and recorded paths named.
    #[must_use]
    pub fn describe(&self, problem: &Problem) -> String {
        match *problem {
            Problem::Unreadable { file, error } => {
                format!("unreadable: {}: {error}", self.name(file))
            }
            Problem::Missing { child } => format!(
                "missing: the parent of {} was not supplied ({})",
                self.name(child),
                self.recorded(child)
            ),
            Problem::Reordered { child, found } => format!(
                "reordered: the parent of {} is {}, which must come right after it",
                self.name(child),
                self.name(found)
            ),
            Problem::Mismatch { child, parent } => {
                let found = self.facts(parent).map_or_else(String::new, |f| {
                    format!(", whose DataWriteGuid is {{{}}}", f.data_write_guid)
                });
                format!(
                    "mismatch: {} is not the parent of {}{found} ({})",
                    self.name(parent),
                    self.name(child),
                    self.recorded(child)
                )
            }
            Problem::Loop { child, back_to } => format!(
                "loop: {} names {} as its parent, which is its own descendant",
                self.name(child),
                self.name(back_to)
            ),
            Problem::SectorSize { child, parent } => format!(
                "sector size: {} and its parent {} have different logical sector sizes",
                self.name(child),
                self.name(parent)
            ),
            Problem::SameFile { first, second } => format!(
                "same file: {} and {} have the same FileWriteGuid",
                self.name(first),
                self.name(second)
            ),
            Problem::NotInChain { file } => {
                format!("not in the chain: nothing leads to {}", self.name(file))
            }
        }
    }

    /// One line describing `note`.
    #[must_use]
    pub fn remark(&self, note: &Note) -> String {
        let pair = |child, parent| format!("{} and {}", self.name(child), self.name(parent));
        match *note {
            Note::Ambiguous { child, parent } => format!(
                "the GUIDs cannot tell which file is the parent of {}; {} is taken because of the order given",
                self.name(child),
                self.name(parent)
            ),
            Note::NameDiffers { child, parent } => format!(
                "{} is linked to {} by GUID under another file name ({})",
                self.name(child),
                self.name(parent),
                self.recorded(child)
            ),
            Note::DiskId { child, parent } => {
                format!("{} have different Virtual Disk IDs", pair(child, parent))
            }
            Note::VirtualSize { child, parent } => {
                format!("{} have different virtual sizes", pair(child, parent))
            }
            Note::LogReplayed { file } => format!(
                "{} has a pending log, replayed in memory; the file is unchanged",
                self.name(file)
            ),
        }
    }

    fn name(&self, file: usize) -> String {
        self.files
            .get(file)
            .map_or_else(String::new, |f| printable(&f.name))
    }

    fn facts(&self, file: usize) -> Option<&FileFacts> {
        self.files.get(file)?.facts.as_ref().ok()
    }

    /// The linkage and the paths the locator of `child` records.
    fn recorded(&self, child: usize) -> String {
        let Some(parent) = self.facts(child).and_then(|f| f.parent.as_ref()) else {
            return String::new();
        };
        let mut out = format!("parent_linkage {{{}}}", parent.linkage);
        for candidate in parent.candidates() {
            let key = match candidate.kind {
                vhdkit::parent::PathKind::Relative => "relative_path",
                vhdkit::parent::PathKind::Volume => "volume_path",
                vhdkit::parent::PathKind::AbsoluteWin32 => "absolute_win32_path",
            };
            let _ = write!(out, ", {key} \"{}\"", printable(candidate.path));
        }
        out
    }
}

/// `text` with control and other unprintable characters escaped and cut at a bound: names and recorded paths go to a
/// terminal, and the recorded ones come from the file.
#[must_use]
pub fn printable(text: &str) -> String {
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i == SHOWN_CHARS {
            out.push_str("...");
            break;
        }
        if matches!(c, '\\' | '"' | '\'') {
            out.push(c);
        } else {
            out.extend(c.escape_debug());
        }
    }
    out
}

/// A source with a cap on the bytes read from it.
struct Budget<'a, S> {
    inner: &'a S,
    used: &'a Cell<u64>,
    tripped: &'a Cell<bool>,
    max: u64,
}

impl<S: ByteSource> ByteSource for Budget<'_, S> {
    fn len(&self) -> u64 {
        self.inner.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), VhdxError> {
        let used = self.used.get().saturating_add(buf.len() as u64);
        if used > self.max {
            self.tripped.set(true);
            return Err(VhdxError::Limit("bytes read"));
        }
        self.used.set(used);
        self.inner.read_at(offset, buf)
    }
}

/// The options every file is opened with. The file length is `vhdkit`'s own bound, not `max_input`: a disk is read
/// in small pieces, never whole.
fn options(limits: &Limits) -> OpenOptions {
    let replay = ReplayLimits::new();
    let cap = replay.overlay_cap().min(limits.max_alloc);
    OpenOptions::new()
        .with_log_replay(true)
        .with_replay_limits(replay.with_overlay_cap(cap))
        .with_chain_overlay_budget(limits.max_total_alloc)
}

fn facts_of<S: ByteSource>(source: &S, limits: &Limits) -> Result<FileFacts, VhdxError> {
    let used = Cell::new(0);
    let tripped = Cell::new(false);
    let budget = Budget {
        inner: source,
        used: &used,
        tripped: &tripped,
        max: limits.max_input,
    };
    let read = Image::open(budget, &options(limits)).and_then(|image| {
        let parent = match image.parent_locator() {
            Some(locator) if image.has_parent() => Some(locator.vhdx()?),
            _ => None,
        };
        Ok(FileFacts {
            virtual_size: image.virtual_size(),
            logical_sector_size: image.logical_sector_size(),
            virtual_disk_id: image.virtual_disk_id(),
            data_write_guid: image.data_write_guid(),
            file_write_guid: image.file_write_guid(),
            log_replayed: image.log_replayed(),
            parent,
        })
    });
    // A read the budget refused can surface as a bad copy of a structure.
    read.map_err(|error| {
        if tripped.get() {
            VhdxError::Limit("bytes read")
        } else {
            error
        }
    })
}

/// The last component of a path written with either separator.
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn name_recorded(want: &VhdxParent, name: &str) -> bool {
    let name = file_name(name);
    want.candidates()
        .any(|c| file_name(c.path).eq_ignore_ascii_case(name))
}

/// Judges the link from the differencing file `child` to its parent, adding what it finds to `report`.
fn judge(report: &mut Report, child: usize, own: &FileFacts, want: &VhdxParent) {
    let count = report.files.len();
    let next = child + 1;
    // The files before `child` that are linked to it one after another: its descendants.
    let mut first_descendant = child;
    while first_descendant > 0 && report.linked[first_descendant - 1] {
        first_descendant -= 1;
    }
    let descendant = |j: usize| j >= first_descendant && j < child;
    let matches: Vec<usize> = (0..count)
        .filter(|&j| j != child)
        .filter(|&j| {
            report
                .facts(j)
                .is_some_and(|f| want.check_linkage(f.data_write_guid).is_ok())
        })
        .collect();
    let others: Vec<usize> = matches
        .iter()
        .copied()
        .filter(|&j| j != next && !descendant(j))
        .collect();
    let named = |j: usize| name_recorded(want, &report.files[j].name);
    let named_other = others.iter().copied().find(|&j| named(j));

    if matches.contains(&next) {
        if let Some(found) = named_other.filter(|_| !named(next)) {
            report.problems.push(Problem::Reordered { child, found });
            return;
        }
        let named_next = named(next);
        report.linked[child] = true;
        let Some(parent) = report.facts(next) else {
            return;
        };
        let (sector, id, size) = (
            parent.logical_sector_size != own.logical_sector_size,
            parent.virtual_disk_id != own.virtual_disk_id,
            parent.virtual_size != own.virtual_size,
        );
        let parent = next;
        if sector {
            report.problems.push(Problem::SectorSize { child, parent });
        }
        if id {
            report.notes.push(Note::DiskId { child, parent });
        }
        if size {
            report.notes.push(Note::VirtualSize { child, parent });
        }
        if !(others.is_empty() || named_next && named_other.is_none()) {
            report.notes.push(Note::Ambiguous { child, parent });
        }
        if !named_next {
            report.notes.push(Note::NameDiffers { child, parent });
        }
        return;
    }

    let problem = if let Some(found) = named_other.or_else(|| others.first().copied()) {
        Problem::Reordered { child, found }
    } else if next < count {
        if report.facts(next).is_none() {
            // Already reported as unreadable.
            return;
        }
        Problem::Mismatch {
            child,
            parent: next,
        }
    } else if let Some(back_to) = matches.iter().copied().find(|&j| {
        // A descendant with the same DataWriteGuid as `child` says nothing: see the module note.
        report
            .facts(j)
            .is_some_and(|f| f.data_write_guid != own.data_write_guid)
    }) {
        Problem::Loop { child, back_to }
    } else {
        Problem::Missing { child }
    };
    report.problems.push(problem);
}

/// Checks that `files`, the leaf first and then each parent nearest first, are the leaf's whole chain.
///
/// Every file is read and every link judged; the report holds every problem, not the first.
///
/// # Errors
///
/// [`Error::Invalid`] for an empty list and [`Error::Limit`] for more files than `max_depth` or `max_count`. A bad
/// file is not an error but a [`Problem`] of the report.
pub fn check<S: ByteSource>(files: &[ChainFile<S>], limits: &Limits) -> Result<Report, Error> {
    if files.is_empty() {
        return Err(Error::Invalid {
            field: "chain",
            offset: 0,
            reason: "no file",
        });
    }
    let count = files.len() as u64;
    let max = u64::from(limits.max_depth).min(limits.max_count);
    if count > max {
        return Err(Error::Limit {
            limit: "chain depth",
            value: count,
            max,
        });
    }
    let mut report = Report {
        files: files
            .iter()
            .map(|f| FileReport {
                name: f.name.clone(),
                facts: facts_of(&f.source, limits),
            })
            .collect(),
        linked: vec![false; files.len()],
        problems: Vec::new(),
        notes: Vec::new(),
    };

    let all = report.files.clone();
    for (file, entry) in all.iter().enumerate() {
        match &entry.facts {
            Err(error) => report.problems.push(Problem::Unreadable {
                file,
                error: *error,
            }),
            Ok(facts) => {
                if facts.log_replayed {
                    report.notes.push(Note::LogReplayed { file });
                }
                let same = all[..file].iter().position(|other| {
                    other
                        .facts
                        .as_ref()
                        .is_ok_and(|o| o.file_write_guid == facts.file_write_guid)
                });
                if let Some(first) = same {
                    report.problems.push(Problem::SameFile {
                        first,
                        second: file,
                    });
                }
            }
        }
    }

    // Where the chain ends in the order given: the first file that has no parent.
    let base = all
        .iter()
        .position(|f| f.facts.as_ref().is_ok_and(|f| f.parent.is_none()));
    // Files after the base that a link from a file of the chain leads to.
    let mut wanted = vec![false; all.len()];
    for (child, entry) in all.iter().enumerate() {
        let after_base = base.is_some_and(|b| child > b);
        if after_base && !wanted[child] {
            report.problems.push(Problem::NotInChain { file: child });
            continue;
        }
        let Ok(own) = &entry.facts else { continue };
        let Some(want) = &own.parent else { continue };
        judge(&mut report, child, own, want);
        if report.linked[child] && child + 1 < wanted.len() {
            wanted[child + 1] = true;
        }
        for problem in &report.problems {
            if let Problem::Reordered { found, .. } = *problem {
                wanted[found] = true;
            }
        }
    }
    Ok(report)
}

/// Why [`open`] did not return an image.
#[derive(Debug)]
pub enum OpenError {
    /// The files are not the leaf's chain.
    Broken(Box<Report>),
    /// The list itself is refused, as by [`check`].
    Refused(Error),
    /// `vhdkit` refused the checked chain.
    Vhdx(VhdxError),
}

/// Hands `vhdkit` the supplied parents in order. The paths it offers are not looked at.
struct Supplied<S>(std::vec::IntoIter<ChainFile<S>>);

impl<S> ParentOpener<S> for Supplied<S> {
    fn open_parent(&mut self, _: &[Candidate<'_>]) -> Result<Option<S>, VhdxError> {
        Ok(self.0.next().map(|f| f.source))
    }
}

/// Runs [`check`] and, if the chain is intact, opens it through `vhdkit` for reading.
///
/// # Errors
///
/// See [`OpenError`].
pub fn open<S: ByteSource>(
    files: Vec<ChainFile<S>>,
    limits: &Limits,
) -> Result<Image<S>, OpenError> {
    let report = check(&files, limits).map_err(OpenError::Refused)?;
    if !report.is_intact() {
        return Err(OpenError::Broken(Box::new(report)));
    }
    let options = options(limits).with_max_chain_depth(files.len());
    let mut rest = files.into_iter();
    // `check` refuses an empty list.
    let leaf = rest.next().ok_or(OpenError::Vhdx(VhdxError::Truncated))?;
    Image::open_chain(leaf.source, &options, &mut Supplied(rest)).map_err(OpenError::Vhdx)
}
