use std::time::Duration;

/// Limits of a session, with defaults that suit a desktop app.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// How long a write by the owner waits for another write of the same file before it is
    /// refused as [`Busy`](crate::SessionError::Busy). Agents wait until the file is free.
    ///
    /// On Windows also how long any write waits for another program that has the file open and does
    /// not let others read or replace it. Agents are refused then too.
    pub owner_wait: Duration,
    /// The largest workbook opened for viewing or editing, bytes. It is read into memory as a whole.
    pub workbook_bytes: u64,
    /// The largest text document opened for viewing or editing, bytes. It is read into memory as a
    /// whole.
    pub document_bytes: u64,
    /// The largest slide deck opened for viewing or editing, bytes. It is read into memory as a whole.
    pub deck_bytes: u64,
    /// The largest delimited file opened for viewing, bytes.
    pub csv_bytes: u64,
    /// Spreadsheets kept open for viewing, at least one. The one used longest ago is dropped
    /// first.
    pub open_files: usize,
    /// Laid-out text documents kept for viewing, at least one. A document shown with and without
    /// its tracked changes counts twice.
    pub open_documents: usize,
    /// Drawn slide decks kept for viewing, at least one.
    pub open_decks: usize,
    /// The largest tile, cells.
    pub tile_cells: u64,
    /// Rows of a large sheet read before its layout is answered. The engine reads further when
    /// they hold few cells.
    pub head_rows: u32,
    /// Matches one search lists.
    pub find_matches: usize,
    /// Cells one [`edit_cells`](crate::Session::edit_cells) writes at most.
    pub edit_cells: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            owner_wait: Duration::from_millis(250),
            workbook_bytes: 200 * 1024 * 1024,
            document_bytes: amba_office::edit_docx::MAX_DOC_BYTES,
            deck_bytes: amba_office::edit_pptx::MAX_DECK_BYTES,
            csv_bytes: 200 * 1024 * 1024,
            open_files: 3,
            open_documents: 4,
            open_decks: 4,
            tile_cells: 256 * 1024,
            head_rows: 2_048,
            find_matches: 20_000,
            edit_cells: 1_000,
        }
    }
}

impl Limits {
    /// These limits with another [`owner_wait`](Limits::owner_wait); zero does not wait.
    pub fn with_owner_wait(mut self, wait: Duration) -> Self {
        self.owner_wait = wait;
        self
    }

    /// These limits with another [`workbook_bytes`](Limits::workbook_bytes).
    pub fn with_workbook_bytes(mut self, bytes: u64) -> Self {
        self.workbook_bytes = bytes;
        self
    }

    /// These limits with another [`document_bytes`](Limits::document_bytes).
    pub fn with_document_bytes(mut self, bytes: u64) -> Self {
        self.document_bytes = bytes;
        self
    }

    /// These limits with another [`deck_bytes`](Limits::deck_bytes).
    pub fn with_deck_bytes(mut self, bytes: u64) -> Self {
        self.deck_bytes = bytes;
        self
    }

    /// These limits with another [`csv_bytes`](Limits::csv_bytes).
    pub fn with_csv_bytes(mut self, bytes: u64) -> Self {
        self.csv_bytes = bytes;
        self
    }

    /// These limits with another [`open_files`](Limits::open_files).
    pub fn with_open_files(mut self, files: usize) -> Self {
        self.open_files = files;
        self
    }

    /// These limits with another [`open_documents`](Limits::open_documents).
    pub fn with_open_documents(mut self, documents: usize) -> Self {
        self.open_documents = documents;
        self
    }

    /// These limits with another [`open_decks`](Limits::open_decks).
    pub fn with_open_decks(mut self, decks: usize) -> Self {
        self.open_decks = decks;
        self
    }

    /// These limits with another [`tile_cells`](Limits::tile_cells).
    pub fn with_tile_cells(mut self, cells: u64) -> Self {
        self.tile_cells = cells;
        self
    }

    /// These limits with another [`head_rows`](Limits::head_rows).
    pub fn with_head_rows(mut self, rows: u32) -> Self {
        self.head_rows = rows;
        self
    }

    /// These limits with another [`find_matches`](Limits::find_matches).
    pub fn with_find_matches(mut self, matches: usize) -> Self {
        self.find_matches = matches;
        self
    }

    /// These limits with another [`edit_cells`](Limits::edit_cells).
    pub fn with_edit_cells(mut self, cells: usize) -> Self {
        self.edit_cells = cells;
        self
    }
}
