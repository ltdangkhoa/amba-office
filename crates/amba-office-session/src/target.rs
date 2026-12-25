use std::path::PathBuf;

/// A file the app allows the session to read and write.
///
/// The app resolves the path and checks that it may be written before it makes a target. The
/// session never interprets a path a person or a model typed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Target {
    /// The absolute path. The file may not exist yet.
    pub path: PathBuf,
    /// The file's name in the app's [`RevisionStore`](crate::RevisionStore), for example its
    /// path inside the project. `None`: no revisions are kept of this file.
    pub store_key: Option<String>,
}

impl Target {
    /// A file whose old versions are kept under `store_key`.
    pub fn new(path: impl Into<PathBuf>, store_key: impl Into<String>) -> Target {
        Target {
            path: path.into(),
            store_key: Some(store_key.into()),
        }
    }

    /// A file without revisions: its writes cannot be undone from the store.
    pub fn without_revisions(path: impl Into<PathBuf>) -> Target {
        Target {
            path: path.into(),
            store_key: None,
        }
    }
}

/// Who makes a change.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Actor {
    /// The person at the app.
    Owner,
    /// A program that works for them.
    #[non_exhaustive]
    Agent {
        /// The run the change belongs to, when the app has runs.
        run_id: Option<String>,
        /// The agent's name for people.
        label: String,
    },
}

impl Actor {
    /// An agent called `label`, in the run `run_id` if there is one.
    pub fn agent(label: impl Into<String>, run_id: Option<String>) -> Actor {
        Actor::Agent {
            run_id,
            label: label.into(),
        }
    }
}

/// What to record about a write besides its content.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct WriteMeta<'a> {
    /// Who writes.
    pub actor: &'a Actor,
    /// The name to store in the document as "last modified by". `None` leaves it as it is.
    pub stamp: Option<&'a str>,
    /// Why, for the file's history.
    pub reason: Option<&'a str>,
    /// The tool or command that writes, for the file's history.
    pub tool: &'a str,
    /// The person agreed that what is written has no password, though the file, or the one it is
    /// made from, has one. Without it such a write is refused, code `crypto_copy_unprotected`.
    pub unprotected: bool,
}

impl<'a> WriteMeta<'a> {
    /// A write by `actor` with `tool`; no name to store and no reason.
    pub fn new(actor: &'a Actor, tool: &'a str) -> WriteMeta<'a> {
        WriteMeta {
            actor,
            stamp: None,
            reason: None,
            tool,
            unprotected: false,
        }
    }

    /// With the name to store as "last modified by".
    pub fn with_stamp(mut self, name: &'a str) -> Self {
        self.stamp = Some(name);
        self
    }

    /// With a reason.
    pub fn with_reason(mut self, reason: &'a str) -> Self {
        self.reason = Some(reason);
        self
    }

    /// With [`unprotected`](WriteMeta::unprotected) on or off.
    pub fn with_unprotected(mut self, unprotected: bool) -> Self {
        self.unprotected = unprotected;
        self
    }
}
