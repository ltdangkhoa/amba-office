//! The activity port, v1: the wire shape of "something wrote (or is about to write) this file".
//!
//! Types only, no IO. Hosts (the AMBA runtime, an MCP server, a file watcher) produce
//! [`ActivityEvent`]s; viewers and history panes consume them. The JSON Schema of the shape
//! ships with the crate as `schema/activity-event.v1.json` and a test keeps it in step with
//! these types.
//!
//! # Versioning
//!
//! `v` is [`ActivityEvent::VERSION`]. A new **optional** field stays v1 (consumers ignore what
//! they do not know). Changing the meaning of a field, or removing one, is v2.
//!
//! # Trust
//!
//! [`ActivitySource::id`] is an opaque string and [`ActivitySource::label`] is display text
//! only: neither is ever used for a permission check.

use serde::{Deserialize, Serialize};

use super::{FileKind, TargetSet};

/// What kind of party produced an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// A run of the AMBA agent runtime; `id` is the run id.
    AmbaRun,
    /// An outside client that reported its write through MCP.
    Mcp,
    /// Something else changed the file (seen by a watcher).
    External,
    /// A kind this version does not know (written by a newer producer).
    #[serde(other)]
    Other,
}

/// Who did it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySource {
    /// What kind of party.
    pub kind: SourceKind,
    /// Opaque identifier, stable for one run or client.
    pub id: String,
    /// Display text only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl ActivitySource {
    /// A run of the AMBA agent runtime.
    pub fn amba_run(run_id: impl Into<String>) -> Self {
        ActivitySource {
            kind: SourceKind::AmbaRun,
            id: run_id.into(),
            label: None,
        }
    }
}

/// Which file, and which version of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityFile {
    /// `/`-separated path under the project folder; empty when the writer had no project.
    pub rel_path: String,
    /// The project the path is under, when the writer had one: a host showing one project per
    /// window ignores the events of another project's file of the same name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// The kind of file.
    pub kind: FileKind,
    /// The file's version after the write (`applied` and `external_change`): an opaque token
    /// the viewers reload by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Where in the write's life the event is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Just before the write: the places it will change.
    Intent,
    /// The write landed: the places that changed.
    Applied,
    /// A new file version with no matching `applied`: somebody else wrote it.
    ExternalChange,
}

/// One activity event, schema version 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent {
    /// Always [`Self::VERSION`].
    pub v: u32,
    /// Who wrote.
    pub source: ActivitySource,
    /// Which file.
    pub file: ActivityFile,
    /// Where in the write's life.
    pub phase: Phase,
    /// 1, 2, 3, ... per file.
    pub seq: u64,
    /// RFC 3339.
    pub at: String,
    /// The places the write will change (`intent`) or changed.
    pub targets: TargetSet,
    /// The revision the write recorded, when the host keeps revisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_id: Option<String>,
}

impl ActivityEvent {
    /// The schema version this crate writes.
    pub const VERSION: u32 = 1;
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{json, Value};

    use super::*;

    fn full() -> ActivityEvent {
        ActivityEvent {
            v: ActivityEvent::VERSION,
            source: ActivitySource {
                kind: SourceKind::AmbaRun,
                id: "run-1".into(),
                label: Some("Agent".into()),
            },
            file: ActivityFile {
                rel_path: "desk/a.xlsx".into(),
                project_id: Some("p1".into()),
                kind: FileKind::Xlsx,
                version: Some("1:2".into()),
            },
            phase: Phase::Applied,
            seq: 3,
            at: "2026-11-15T00:00:00Z".into(),
            targets: TargetSet::new(),
            revision_id: Some("rev-1".into()),
        }
    }

    fn minimal() -> ActivityEvent {
        let f = full();
        ActivityEvent {
            revision_id: None,
            file: ActivityFile {
                version: None,
                project_id: None,
                ..f.file.clone()
            },
            source: ActivitySource {
                label: None,
                ..f.source.clone()
            },
            ..f
        }
    }

    fn schema() -> Value {
        serde_json::from_str(include_str!("../../schema/activity-event.v1.json")).unwrap()
    }

    fn keys(v: &Value) -> BTreeSet<String> {
        v.as_object().unwrap().keys().cloned().collect()
    }

    fn strings(v: &Value) -> BTreeSet<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect()
    }

    fn name<T: Serialize>(t: T) -> String {
        serde_json::to_value(t)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn schema_property_names_match_the_types() {
        let s = schema();
        let wire = serde_json::to_value(full()).unwrap();
        assert_eq!(keys(&s["properties"]), keys(&wire), "top level");
        assert_eq!(
            keys(&s["properties"]["source"]["properties"]),
            keys(&wire["source"]),
            "source"
        );
        assert_eq!(
            keys(&s["properties"]["file"]["properties"]),
            keys(&wire["file"]),
            "file"
        );
        assert_eq!(
            keys(&s["properties"]["targets"]["properties"]),
            keys(&wire["targets"]),
            "targets"
        );
    }

    #[test]
    fn schema_required_fields_are_the_non_optional_ones() {
        let s = schema();
        let wire = serde_json::to_value(minimal()).unwrap();
        assert_eq!(strings(&s["required"]), keys(&wire));
        assert_eq!(
            strings(&s["properties"]["source"]["required"]),
            keys(&wire["source"])
        );
        assert_eq!(
            strings(&s["properties"]["file"]["required"]),
            keys(&wire["file"])
        );
    }

    #[test]
    fn schema_enums_match_the_types() {
        let s = schema();
        // `other` is what an unknown kind reads as; a producer never writes it.
        let kinds: BTreeSet<String> = [SourceKind::AmbaRun, SourceKind::Mcp, SourceKind::External]
            .into_iter()
            .map(name)
            .collect();
        assert_eq!(
            strings(&s["properties"]["source"]["properties"]["kind"]["enum"]),
            kinds
        );
        let phases: BTreeSet<String> = [Phase::Intent, Phase::Applied, Phase::ExternalChange]
            .into_iter()
            .map(name)
            .collect();
        assert_eq!(strings(&s["properties"]["phase"]["enum"]), phases);
        let files: BTreeSet<String> = [
            FileKind::Xlsx,
            FileKind::Docx,
            FileKind::Pptx,
            FileKind::Other,
        ]
        .into_iter()
        .map(name)
        .collect();
        assert_eq!(
            strings(&s["properties"]["file"]["properties"]["kind"]["enum"]),
            files
        );
        assert_eq!(s["properties"]["v"]["const"], json!(ActivityEvent::VERSION));
    }

    #[test]
    fn round_trips_and_is_camel_case() {
        let e = full();
        let wire = serde_json::to_value(&e).unwrap();
        assert_eq!(wire["file"]["relPath"], "desk/a.xlsx");
        assert_eq!(wire["revisionId"], "rev-1");
        assert_eq!(wire["source"]["kind"], "amba_run");
        assert_eq!(wire["phase"], "applied");
        assert_eq!(serde_json::from_value::<ActivityEvent>(wire).unwrap(), e);
    }

    #[test]
    fn optional_fields_are_omitted_and_unknown_ones_ignored() {
        let mut wire = serde_json::to_value(minimal()).unwrap();
        assert!(
            wire.get("revisionId").is_none()
                && wire["file"].get("version").is_none()
                && wire["source"].get("label").is_none()
        );
        wire["futureField"] = json!(true);
        assert!(
            serde_json::from_value::<ActivityEvent>(wire).is_ok(),
            "a new optional field stays v1"
        );
    }

    #[test]
    fn an_unknown_source_kind_reads_as_other() {
        let mut wire = serde_json::to_value(full()).unwrap();
        wire["source"]["kind"] = json!("carrier_pigeon");
        assert_eq!(
            serde_json::from_value::<ActivityEvent>(wire)
                .unwrap()
                .source
                .kind,
            SourceKind::Other
        );
    }
}
