//! The checkpoint tree as the management view states it.
//!
//! Property names and `VirtualSystemType` strings are those of the `Msvm_VirtualSystemSettingData` class page
//! (`msdocs:msvm-virtualsystemsettingdata§properties`).
//!
//! # Accepted input
//!
//! One UTF-8 JSON document, with or without a byte order mark: an array with one object for each
//! `Msvm_VirtualSystemSettingData` instance, or one such object by itself. Each object maps property names,
//! spelled exactly as on the class page, to values:
//!
//! | Property | JSON value |
//! |---|---|
//! | `InstanceID`, `ElementName`, `VirtualSystemIdentifier`, `VirtualSystemType`, `Parent` | string |
//! | `CreationTime` | string, kept as written and not interpreted |
//! | `SnapshotDataRoot`, `GuestStateDataRoot`, `GuestStateFile` | string, never opened or joined |
//! | `IsSaved` | `true` or `false` |
//! | `UserSnapshotType` | whole number from 0 to 65535 |
//!
//! A property may be absent or `null`. Other members are ignored. A value of another JSON type is a
//! [`Finding::WrongType`] and reads as absent.
//!
//! `Parent` is an object path. The one form read is a path that ends in
//! `Msvm_VirtualSystemSettingData.InstanceID="..."`, with `\\` and `\"` escaped inside the quotes; any server
//! and namespace before the class name are ignored. The class page says the value is an object path and does
//! not give its syntax, so this form is unconfirmed; another form is a [`Finding::UnreadableParent`].
//!
//! The shape is meant to be what PowerShell's `ConvertTo-Json` writes for the listed properties of those
//! objects. That has not been observed: how it writes `CreationTime`, and the file encoding it is saved in,
//! are not confirmed.

use std::collections::BTreeMap;

use machinekit_core::{Budget, Limits, Result};

use crate::json::{self, Value};

/// What a settings object represents, from `VirtualSystemType`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemType {
    /// `Microsoft:Hyper-V:System:Realized`
    Realized,
    /// `Microsoft:Hyper-V:System:Planned`
    Planned,
    /// `Microsoft:Hyper-V:Snapshot:Realized`
    SnapshotRealized,
    /// `Microsoft:Hyper-V:Snapshot:Recovery`
    SnapshotRecovery,
    /// `Microsoft:Hyper-V:Snapshot:Planned`
    SnapshotPlanned,
    /// `Microsoft:Hyper-V:Snapshot:Missing`
    SnapshotMissing,
    /// `Microsoft:Hyper-V:Snapshot:Replica:Standard`
    ReplicaStandard,
    /// `Microsoft:Hyper-V:Snapshot:Replica:ApplicationConsistent`
    ReplicaApplicationConsistent,
    /// `Microsoft:Hyper-V:Snapshot:Replica:PlannedFailover`
    ReplicaPlannedFailover,
    /// A string the class page does not list.
    Other(String),
}

impl SystemType {
    fn from_value(value: String) -> Self {
        match value.as_str() {
            "Microsoft:Hyper-V:System:Realized" => Self::Realized,
            "Microsoft:Hyper-V:System:Planned" => Self::Planned,
            "Microsoft:Hyper-V:Snapshot:Realized" => Self::SnapshotRealized,
            "Microsoft:Hyper-V:Snapshot:Recovery" => Self::SnapshotRecovery,
            "Microsoft:Hyper-V:Snapshot:Planned" => Self::SnapshotPlanned,
            "Microsoft:Hyper-V:Snapshot:Missing" => Self::SnapshotMissing,
            "Microsoft:Hyper-V:Snapshot:Replica:Standard" => Self::ReplicaStandard,
            "Microsoft:Hyper-V:Snapshot:Replica:ApplicationConsistent" => {
                Self::ReplicaApplicationConsistent
            }
            "Microsoft:Hyper-V:Snapshot:Replica:PlannedFailover" => Self::ReplicaPlannedFailover,
            _ => Self::Other(value),
        }
    }
}

/// One settings object of the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// Position of the object in the input, from 0.
    pub record: usize,
    /// `InstanceID`.
    pub instance_id: Option<String>,
    /// `ElementName`.
    pub element_name: Option<String>,
    /// `VirtualSystemIdentifier`.
    pub system_identifier: Option<String>,
    /// `VirtualSystemType`.
    pub system_type: Option<SystemType>,
    /// `Parent` as written.
    pub parent_path: Option<String>,
    /// Index into [`Tree::nodes`] of the parent. Following it always ends.
    pub parent: Option<usize>,
    /// `CreationTime` as written.
    pub creation_time: Option<String>,
    /// `SnapshotDataRoot`.
    pub snapshot_data_root: Option<String>,
    /// `GuestStateDataRoot`.
    pub guest_state_data_root: Option<String>,
    /// `GuestStateFile`.
    pub guest_state_file: Option<String>,
    /// `IsSaved`: the configuration names a saved state file. It does not say that the file exists.
    pub is_saved: Option<bool>,
    /// `UserSnapshotType`.
    pub user_snapshot_type: Option<u16>,
}

/// Something in the export that does not fit a tree. Records are positions in the input, from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    /// An array element that is not an object. It has no node.
    NotAnObject {
        /// The element.
        record: usize,
    },
    /// A property has a JSON value of the wrong type.
    WrongType {
        /// The object.
        record: usize,
        /// The property.
        property: &'static str,
    },
    /// An object with no `InstanceID`. Nothing can name it as a parent.
    MissingId {
        /// The object.
        record: usize,
    },
    /// Several objects with one `InstanceID`.
    DuplicateId {
        /// The id.
        instance_id: String,
        /// The objects that have it.
        records: Vec<usize>,
    },
    /// `Parent` is not in the one form read.
    UnreadableParent {
        /// The child.
        record: usize,
    },
    /// `Parent` names an id that no object has.
    MissingParent {
        /// The child.
        record: usize,
        /// The id named.
        instance_id: String,
    },
    /// `Parent` names an id that several objects have. None is chosen.
    AmbiguousParent {
        /// The child.
        record: usize,
        /// The id named.
        instance_id: String,
    },
    /// Parent references that lead back to where they started. These nodes are given no parent.
    Cycle {
        /// The objects of the cycle, each followed by its parent.
        records: Vec<usize>,
    },
}

/// Whether a state file belongs to a checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Association {
    /// No explicit key is known that ties the file to a checkpoint.
    Unassociated,
}

/// The settings objects of an export, linked by `Parent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// One node for each object, in input order.
    pub nodes: Vec<Node>,
    /// Everything that did not fit.
    pub findings: Vec<Finding>,
    /// `(parent, child)` for every link, sorted.
    links: Vec<(usize, usize)>,
}

impl Tree {
    /// Reads an export of the shape described in the [module documentation](self).
    ///
    /// # Errors
    ///
    /// The input is not one JSON document, repeats a member name, is neither an array nor an object, or
    /// exceeds `limits`; the document, the nodes and their child index share `max_total_alloc`. A document that reads but does not form a tree is returned with [`Tree::findings`].
    pub fn parse(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let mut budget = Budget::new(limits);
        let records = match json::parse(bytes, &mut budget)? {
            Value::Array(items) => items,
            object @ Value::Object(_) => vec![object],
            _ => {
                return Err(machinekit_core::Error::Invalid {
                    field: "export",
                    offset: 0,
                    reason: "neither an array nor an object",
                });
            }
        };
        let count = records
            .iter()
            .filter(|value| matches!(value, Value::Object(_)))
            .count() as u64;
        let mut tree = Self {
            nodes: budget.vec(count)?,
            findings: Vec::new(),
            links: Vec::new(),
        };
        for (record, value) in records.into_iter().enumerate() {
            if let Value::Object(members) = value {
                let node = node(record, members, &mut tree.findings);
                tree.nodes.push(node);
            } else {
                tree.findings.push(Finding::NotAnObject { record });
            }
        }
        tree.link();
        tree.cut_cycles();
        // A node has at most one parent, so there are no more links than nodes.
        tree.links = budget.vec(count)?;
        let links = tree.nodes.iter().enumerate();
        tree.links
            .extend(links.filter_map(|(child, node)| Some((node.parent?, child))));
        tree.links.sort_unstable();
        Ok(tree)
    }

    /// Indices of the nodes that have no parent.
    pub fn roots(&self) -> impl Iterator<Item = usize> {
        (0..self.nodes.len()).filter(|&i| self.nodes[i].parent.is_none())
    }

    /// Indices of the children of node `parent`, ascending.
    ///
    /// They are as [`Tree::parse`] linked them; a later change to [`Tree::nodes`] is not seen here.
    pub fn children(&self, parent: usize) -> impl Iterator<Item = usize> {
        let from = self.links.partition_point(|&(p, _)| p < parent);
        self.links[from..]
            .iter()
            .take_while(move |&&(p, _)| p == parent)
            .map(|&(_, child)| child)
    }

    /// Says which checkpoint a state file belongs to.
    ///
    /// The answer is always [`Association::Unassociated`]: no explicit key is known that ties a state file to
    /// a checkpoint (`docs/formats.md`). A file name or path is not such a key, even where it contains an
    /// `InstanceID` or equals a `GuestStateFile`, so `_file` is not looked at.
    #[must_use]
    pub fn associate(&self, _file: &str) -> Association {
        Association::Unassociated
    }

    fn link(&mut self) {
        let mut ids: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, node) in self.nodes.iter().enumerate() {
            match &node.instance_id {
                Some(id) => ids.entry(id.clone()).or_default().push(index),
                None => self.findings.push(Finding::MissingId {
                    record: node.record,
                }),
            }
        }
        for (id, indices) in &ids {
            if indices.len() > 1 {
                self.findings.push(Finding::DuplicateId {
                    instance_id: id.clone(),
                    records: indices.iter().map(|&i| self.nodes[i].record).collect(),
                });
            }
        }
        for node in &mut self.nodes {
            let Some(path) = &node.parent_path else {
                continue;
            };
            let record = node.record;
            let Some(id) = parent_id(path) else {
                self.findings.push(Finding::UnreadableParent { record });
                continue;
            };
            match ids.get(&id).map(Vec::as_slice) {
                Some([parent]) => node.parent = Some(*parent),
                Some(_) => self.findings.push(Finding::AmbiguousParent {
                    record,
                    instance_id: id,
                }),
                None => self.findings.push(Finding::MissingParent {
                    record,
                    instance_id: id,
                }),
            }
        }
    }

    /// Every node has at most one parent, so one walk from each node, never visiting a node twice, finds
    /// every cycle.
    fn cut_cycles(&mut self) {
        const NEW: usize = usize::MAX;
        // The walk that first visited each node.
        let mut walk = vec![NEW; self.nodes.len()];
        for start in 0..self.nodes.len() {
            let mut at = Some(start);
            while let Some(index) = at.filter(|&i| walk[i] == NEW) {
                walk[index] = start;
                at = self.nodes[index].parent;
            }
            let Some(entry) = at.filter(|&i| walk[i] == start) else {
                continue;
            };
            let mut records = Vec::new();
            let mut index = entry;
            loop {
                records.push(self.nodes[index].record);
                match self.nodes[index].parent.take() {
                    Some(next) if next != entry => index = next,
                    _ => break,
                }
            }
            self.findings.push(Finding::Cycle { records });
        }
    }
}

fn node(record: usize, members: Vec<(String, Value)>, findings: &mut Vec<Finding>) -> Node {
    let mut members: BTreeMap<String, Value> = members.into_iter().collect();
    let mut wrong = |property| findings.push(Finding::WrongType { record, property });
    let mut text = |property: &'static str| match members.remove(property) {
        Some(Value::String(text)) => Some(text),
        None | Some(Value::Null) => None,
        Some(_) => {
            wrong(property);
            None
        }
    };
    let instance_id = text("InstanceID");
    let element_name = text("ElementName");
    let system_identifier = text("VirtualSystemIdentifier");
    let system_type = text("VirtualSystemType").map(SystemType::from_value);
    let parent_path = text("Parent");
    let creation_time = text("CreationTime");
    let snapshot_data_root = text("SnapshotDataRoot");
    let guest_state_data_root = text("GuestStateDataRoot");
    let guest_state_file = text("GuestStateFile");
    let is_saved = match members.remove("IsSaved") {
        Some(Value::Bool(value)) => Some(value),
        None | Some(Value::Null) => None,
        Some(_) => {
            wrong("IsSaved");
            None
        }
    };
    let user_snapshot_type = match members.remove("UserSnapshotType") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let number = match value {
                Value::Number(text) => text.parse().ok(),
                _ => None,
            };
            if number.is_none() {
                wrong("UserSnapshotType");
            }
            number
        }
    };
    Node {
        record,
        instance_id,
        element_name,
        system_identifier,
        system_type,
        parent_path,
        parent: None,
        creation_time,
        snapshot_data_root,
        guest_state_data_root,
        guest_state_file,
        is_saved,
        user_snapshot_type,
    }
}

/// The `InstanceID` a parent object path names, if the path has the one form read.
fn parent_id(path: &str) -> Option<String> {
    const KEY: &str = "msvm_virtualsystemsettingdata.instanceid=\"";
    // Lowercasing ASCII keeps every byte position.
    let start = path.to_ascii_lowercase().find(KEY)?;
    if start != 0 && !path[..start].ends_with(':') {
        return None;
    }
    let mut chars = path[start + KEY.len()..].chars();
    let mut id = String::new();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                escaped @ ('\\' | '"') => id.push(escaped),
                _ => return None,
            },
            other => id.push(other),
        }
    }
    chars.next().is_none().then_some(id)
}
