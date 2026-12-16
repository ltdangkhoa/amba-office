//! Font library: the faces the engine may use, family matching with an Office alias table,
//! style resolution (real, variable or synthetic bold/italic) and per-character fallback.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use cosmic_text::fontdb;
use rustybuzz::ttf_parser::Tag;
use serde::{Deserialize, Serialize};

use super::font_class::{class_substitute, partial_family, CLASS_ALIASES};
use super::script::FallbackScript;

/// Office font families and the metric-compatible families that stand in for them.
///
/// The substitutes have the same advance widths as the originals, so line breaks match
/// Office once the substitute files are loaded. Carlito, Caladea and Liberation Sans, Serif
/// and Mono are bundled (feature `bundled-fonts`, on by default) and loaded by
/// [`FontLibrary::bundled`].
///
/// These are *metric* aliases: whenever the substitute is loaded it wins over a loaded face
/// of the requested family itself, so a real Calibri, Arial or Times New Roman added with
/// [`FontLibrary::load_system_fonts`] is never used and these families lay out the same on
/// every machine. [`FontLibrary::set_alias`] replaces one with an ordinary alias.
pub const DEFAULT_ALIASES: &[(&str, &str)] = &[
    ("Calibri", "Carlito"),
    ("Calibri Light", "Carlito"),
    ("Cambria", "Caladea"),
    ("Arial", "Liberation Sans"),
    ("Helvetica", "Liberation Sans"),
    ("Times New Roman", "Liberation Serif"),
    ("Times", "Liberation Serif"),
    ("Courier New", "Liberation Mono"),
    ("Courier", "Liberation Mono"),
    // StarOffice's metric twins of Times New Roman, Arial and Courier New.
    ("Thorndale AMT", "Liberation Serif"),
    ("Thorndale", "Liberation Serif"),
    ("Albany AMT", "Liberation Sans"),
    ("Albany", "Liberation Sans"),
    ("Cumberland AMT", "Liberation Mono"),
    ("Cumberland", "Liberation Mono"),
];

/// Families tried, in order, when neither a requested family nor its alias is loaded, and
/// for characters the resolved face has no glyph for.
pub const DEFAULT_FALLBACK: &[&str] = &["Noto Sans"];

/// The Office or system family a missing metric twin stands for: tried when an alias points
/// to a twin that is not loaded (a host with system fonts only).
const SYSTEM_TWINS: &[(&str, &str)] = &[
    ("Carlito", "Calibri"),
    ("Caladea", "Cambria"),
    ("Liberation Sans", "Arial"),
    ("Liberation Serif", "Times New Roman"),
    ("Liberation Mono", "Courier New"),
];

/// Common system families tried, by class, when neither a family, its aliases nor the
/// fallback families are loaded, before any other loaded face.
const SYSTEM_SANS: &[&str] = &[
    "Arial",
    "Helvetica Neue",
    "Helvetica",
    "Segoe UI",
    "Liberation Sans",
    "DejaVu Sans",
    "Noto Sans",
];
const SYSTEM_SERIF: &[&str] = &[
    "Times New Roman",
    "Times",
    "Liberation Serif",
    "DejaVu Serif",
];
const SYSTEM_MONO: &[&str] = &[
    "Courier New",
    "Courier",
    "Menlo",
    "Consolas",
    "Liberation Mono",
    "DejaVu Sans Mono",
    "DejaVu Mono",
];

/// Name parts of faces that never serve as the general fallback (symbols, emoji, the
/// last-resort box font).
const NOT_TEXT_FACES: &[&str] = &[
    "symbol",
    "emoji",
    "lastresort",
    "last resort",
    "dingbat",
    "wingding",
    "webding",
    "marlett",
    "ornament",
    "music",
];

/// Weight at or above which a face counts as bold.
const BOLD_WEIGHT: u16 = 600;

/// Index of a face in a [`FontLibrary`]. Faces are numbered in load order, so the bundled
/// faces always have the same ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FaceId(pub u32);

/// Description of one loaded face.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceInfo {
    /// The face's (first, English) family name.
    pub family: String,
    /// The face's own weight (the default instance for a variable font).
    pub weight: u16,
    /// Whether the face is italic or oblique.
    pub italic: bool,
    /// Whether the face has a variable `wght` axis reaching 700.
    pub variable_weight: bool,
    /// Whether the face came from [`FontLibrary::load_system_fonts`] rather than bundled or
    /// caller-supplied data.
    pub system: bool,
}

/// A face plus how to draw it in a requested style: what [`FontLibrary::resolve`] returns
/// and what every [`super::GlyphSpan`] carries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolvedFont {
    /// The face.
    pub face: FaceId,
    /// The face's family name (after alias and fallback resolution).
    pub family: String,
    /// The weight drawn: 700 for bold (real, variable or synthetic), else the face's weight.
    pub weight: u16,
    /// Whether the text is drawn italic (real or synthetic).
    pub italic: bool,
    /// The `wght` axis value applied to a variable face, if any.
    pub wght: Option<f32>,
    /// Bold is synthesised by stroking the outlines (the face has no bold).
    pub synthetic_bold: bool,
    /// Italic is synthesised by slanting the outlines 12° (the face has no italic).
    pub synthetic_italic: bool,
}

type FontData = Arc<dyn AsRef<[u8]> + Send + Sync>;

struct Slot {
    id: fontdb::ID,
    index: u32,
    info: FaceInfo,
    data: OnceLock<Option<FontData>>,
    /// Whether the face's licence allows embedding a subset (system faces, read on first use).
    embeddable: OnceLock<bool>,
}

/// Key of [`FontLibrary`]'s per-grapheme script fallback memo: the scripts tried, bold,
/// italic and the grapheme.
type ScriptKey = (Vec<FallbackScript>, bool, bool, String);

/// Loaded faces of a script's fallback list, per script and style (bold, italic).
type ScriptFaces = HashMap<(FallbackScript, bool, bool), Arc<[FaceId]>>;

/// The set of font faces the text engine may use.
///
/// Wraps a `fontdb` database (the one `cosmic-text` uses). Layout only ever uses faces in
/// the library, so two machines with the same library produce the same layout:
/// [`FontLibrary::bundled`] is deterministic, and system fonts are an explicit opt-in.
///
/// Family names match case-insensitively. [`FontLibrary::resolve`] tries, in order: the
/// metric alias ([`DEFAULT_ALIASES`]: Calibri is always Carlito), the family itself (a face
/// added by the caller or bundled before a system face of the same family), its class alias
/// ([`CLASS_ALIASES`], then [`class_substitute`]), the fallback families
/// ([`DEFAULT_FALLBACK`]), and finally the first loaded face.
pub struct FontLibrary {
    db: fontdb::Database,
    slots: Vec<Slot>,
    /// Every family name (lower case, all languages) to its faces, in load order.
    families: HashMap<String, Vec<u32>>,
    /// Metric aliases: tried before the family itself.
    metric_aliases: HashMap<String, String>,
    /// Class and caller aliases: tried when the family itself is not loaded.
    aliases: HashMap<String, String>,
    fallback: Vec<String>,
    /// Loaded, embeddable faces of each script's fallback list, per style (built on first use).
    script_faces: Mutex<ScriptFaces>,
    /// The face each grapheme falls back to, per script order and style: a document never
    /// probes a system face twice for the same character.
    script_memo: Mutex<HashMap<ScriptKey, Option<FaceId>>>,
    /// Changes whenever the faces, aliases or fallbacks change (and is unique per library):
    /// what a cache of laid-out text keys the library by ([`FontLibrary::revision`]).
    revision: u64,
}

/// Source of [`FontLibrary::revision`] values.
static REVISIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_revision() -> u64 {
    REVISIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn alias_map(table: &[(&str, &str)]) -> HashMap<String, String> {
    table
        .iter()
        .map(|(from, to)| (from.to_lowercase(), to.to_string()))
        .collect()
}

impl std::fmt::Debug for FontLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontLibrary")
            .field(
                "faces",
                &self.slots.iter().map(|s| &s.info).collect::<Vec<_>>(),
            )
            .field("fallback", &self.fallback)
            .finish()
    }
}

impl Default for FontLibrary {
    fn default() -> FontLibrary {
        FontLibrary::new()
    }
}

impl FontLibrary {
    /// An empty library with the default metric and class alias tables and fallback families.
    pub fn new() -> FontLibrary {
        FontLibrary {
            db: fontdb::Database::new(),
            slots: Vec::new(),
            families: HashMap::new(),
            metric_aliases: alias_map(DEFAULT_ALIASES),
            aliases: alias_map(CLASS_ALIASES),
            fallback: DEFAULT_FALLBACK.iter().map(|s| s.to_string()).collect(),
            script_faces: Mutex::new(HashMap::new()),
            script_memo: Mutex::new(HashMap::new()),
            revision: next_revision(),
        }
    }

    /// A stamp of this library's content: unique per library and changed by every call that
    /// adds a face or changes an alias or the fallbacks. Text laid out with two libraries of
    /// the same revision is the same, so a cache of laid-out text may key on it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The faces bundled with the crate, in this order (without the `fallback-fonts` feature
    /// Noto Sans and Fira Mono are left out and the numbering starts at Carlito; with neither
    /// feature the library is empty): Noto Sans (variable, so bold is its
    /// `wght` 700 instance) as face 0, Fira Mono Medium as face 1, then, with the default
    /// feature `bundled-fonts`, Carlito Regular, Bold, Italic and Bold Italic (faces 2–5),
    /// Caladea (faces 6–9), Liberation Sans (faces 10–13), Liberation Serif (faces 14–17) and
    /// Liberation Mono (faces 18–21), each in the same order:
    /// [`crate::fonts::METRIC_COMPATIBLE_TTFS`].
    ///
    /// Calibri, Cambria, Arial and Helvetica, Times New Roman and Times, and Courier New and
    /// Courier then resolve through [`DEFAULT_ALIASES`] to their metric twins with real bold
    /// and italic faces. Characters a face lacks (Caladea has no Vietnamese letters outside
    /// Latin-1 and Latin Extended-A, such as "ơ", "ư" or "ệ") come from the fallback chain,
    /// Noto Sans first.
    pub fn bundled() -> FontLibrary {
        #[allow(unused_mut)]
        let mut lib = FontLibrary::new();
        #[cfg(feature = "fallback-fonts")]
        {
            lib.add_static_font(crate::fonts::NOTO_SANS_TTF);
            lib.add_static_font(crate::fonts::FIRA_MONO_TTF);
        }
        for data in crate::fonts::METRIC_COMPATIBLE_TTFS {
            lib.add_static_font(data);
        }
        lib
    }

    /// Adds every face of a font file held in static memory; returns their ids.
    pub fn add_static_font(&mut self, data: &'static [u8]) -> Vec<FaceId> {
        self.add_source(fontdb::Source::Binary(Arc::new(data)), false)
    }

    /// Adds every face of a font file (TTF, OTF or a collection); returns their ids. Data
    /// that is not a font adds nothing.
    pub fn add_font_data(&mut self, data: Vec<u8>) -> Vec<FaceId> {
        self.add_source(fontdb::Source::Binary(Arc::new(data)), false)
    }

    /// Adds the operating system's fonts after the faces already loaded. Layout then depends
    /// on the machine; tests and goldens use [`FontLibrary::bundled`] only.
    ///
    /// Only the face list is read here; a system face's file is read the first time a run is
    /// laid out in it. A family that is already loaded (bundled Noto Sans, Carlito, …) keeps
    /// its loaded faces even when the machine has its own copy, and the metric aliases keep
    /// winning over installed Office fonts. System faces serve runs that ask for their family,
    /// and as per-character fallback only through the per-script lists of
    /// [`super::FallbackScript`] (Japanese, Chinese, Korean, Thai): a character no bundled face
    /// has reads at most the listed faces' files, never every font file on the machine. A
    /// system face whose licence forbids embedding ([`FontLibrary::embeddable`]) is skipped.
    pub fn load_system_fonts(&mut self) {
        let before: std::collections::HashSet<fontdb::ID> =
            self.slots.iter().map(|s| s.id).collect();
        self.db.load_system_fonts();
        let mut new: Vec<&fontdb::FaceInfo> = self
            .db
            .faces()
            .filter(|f| !before.contains(&f.id))
            .collect();
        // Directory scan order differs between machines; sort for a stable numbering.
        new.sort_by(|a, b| {
            (family_of(a), &a.post_script_name).cmp(&(family_of(b), &b.post_script_name))
        });
        let infos: Vec<fontdb::FaceInfo> = new.into_iter().cloned().collect();
        for f in infos {
            self.push_slot(&f, true);
        }
    }

    fn add_source(&mut self, source: fontdb::Source, system: bool) -> Vec<FaceId> {
        let ids = self.db.load_font_source(source);
        let mut out = Vec::new();
        for id in ids {
            if let Some(f) = self.db.face(id).cloned() {
                out.push(self.push_slot(&f, system));
            }
        }
        out
    }

    fn push_slot(&mut self, f: &fontdb::FaceInfo, system: bool) -> FaceId {
        let id = FaceId(self.slots.len() as u32);
        let slot = Slot {
            id: f.id,
            index: f.index,
            info: FaceInfo {
                family: family_of(f).to_string(),
                weight: f.weight.0,
                italic: f.style != fontdb::Style::Normal,
                variable_weight: false,
                system,
            },
            data: OnceLock::new(),
            embeddable: OnceLock::new(),
        };
        self.slots.push(slot);
        self.revision = next_revision();
        if let Ok(m) = self.script_faces.get_mut() {
            m.clear();
        }
        if let Ok(m) = self.script_memo.get_mut() {
            m.clear();
        }
        for (name, _) in &f.families {
            let faces = self.families.entry(name.to_lowercase()).or_default();
            if !faces.contains(&id.0) {
                faces.push(id.0);
            }
        }
        // Non-system faces are in memory already: read the wght axis now.
        if !system {
            let wght = self
                .face(id, None)
                .map(|face| has_wght_700(&face))
                .unwrap_or(false);
            self.slots[id.0 as usize].info.variable_weight = wght;
        }
        id
    }

    /// A copy of the face `like` (its data and style) listed under `family` as a system face:
    /// lets tests stand in for an installed font without depending on the machine.
    #[cfg(all(test, feature = "bundled-fonts"))]
    pub(crate) fn add_fake_system_face(&mut self, like: FaceId, family: &str) -> FaceId {
        let slot = &self.slots[like.0 as usize];
        let mut info = self.db.face(slot.id).expect("loaded face").clone();
        info.families = vec![(family.to_string(), fontdb::Language::English_UnitedStates)];
        self.db.push_face_info(info);
        let known: std::collections::HashSet<fontdb::ID> =
            self.slots.iter().map(|s| s.id).collect();
        let info = self
            .db
            .faces()
            .find(|f| !known.contains(&f.id))
            .expect("pushed face")
            .clone();
        self.push_slot(&info, true)
    }

    /// Adds every face of `data` as if it were installed on the machine (a system face): lets
    /// tests stand in for the per-script fallback faces without depending on the machine.
    #[cfg(test)]
    pub(crate) fn add_test_system_font(&mut self, data: Vec<u8>) -> Vec<FaceId> {
        self.add_source(fontdb::Source::Binary(Arc::new(data)), true)
    }

    /// Maps `family` (case-insensitive) to `substitute` when `family` is not loaded. Replaces
    /// the family's metric alias, if it has one.
    pub fn set_alias(&mut self, family: &str, substitute: &str) {
        let key = family.to_lowercase();
        self.metric_aliases.remove(&key);
        self.aliases.insert(key, substitute.to_string());
        self.revision = next_revision();
    }

    /// Maps `family` (case-insensitive) to `substitute` even when `family` is loaded (as long
    /// as `substitute` is), like the [`DEFAULT_ALIASES`].
    pub fn set_metric_alias(&mut self, family: &str, substitute: &str) {
        let key = family.to_lowercase();
        self.aliases.remove(&key);
        self.metric_aliases.insert(key, substitute.to_string());
        self.revision = next_revision();
    }

    /// The substitute family for `family`: its metric alias, else its class or caller alias,
    /// else the class its name suggests ([`class_substitute`]).
    pub fn alias(&self, family: &str) -> Option<&str> {
        let key = family.to_lowercase();
        self.metric_aliases
            .get(&key)
            .or_else(|| self.aliases.get(&key))
            .map(String::as_str)
            .or_else(|| class_substitute(family))
    }

    /// Replaces the fallback families (tried in order).
    pub fn set_fallback(&mut self, families: &[&str]) {
        self.fallback = families.iter().map(|s| s.to_string()).collect();
        self.revision = next_revision();
    }

    /// Number of loaded faces.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether no face is loaded.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Description of a loaded face.
    pub fn face_info(&self, id: FaceId) -> Option<&FaceInfo> {
        self.slots.get(id.0 as usize).map(|s| &s.info)
    }

    /// Whether a face of `family` (case-insensitive, no alias) is loaded.
    pub fn has_family(&self, family: &str) -> bool {
        self.families.contains_key(&family.to_lowercase())
    }

    /// The font file bytes and face index of a face (system fonts are read on first use).
    pub fn face_data(&self, id: FaceId) -> Option<(&[u8], u32)> {
        let slot = self.slots.get(id.0 as usize)?;
        let data = slot
            .data
            .get_or_init(|| match self.db.face_source(slot.id)?.0 {
                fontdb::Source::Binary(d) => Some(d),
                fontdb::Source::SharedFile(_, d) => Some(d),
                fontdb::Source::File(path) => {
                    std::fs::read(path).ok().map(|v| Arc::new(v) as FontData)
                }
            });
        data.as_ref().map(|d| ((**d).as_ref(), slot.index))
    }

    /// A parsed shaping face, with the `wght` axis set when `wght` is given.
    pub(crate) fn face(&self, id: FaceId, wght: Option<f32>) -> Option<rustybuzz::Face<'_>> {
        let (data, index) = self.face_data(id)?;
        let mut face = rustybuzz::Face::from_slice(data, index)?;
        if let Some(w) = wght {
            face.set_variations(&[rustybuzz::Variation {
                tag: Tag::from_bytes(b"wght"),
                value: w,
            }]);
        }
        Some(face)
    }

    fn variable_weight(&self, id: FaceId) -> bool {
        let slot = &self.slots[id.0 as usize];
        if slot.info.system {
            self.face(id, None)
                .map(|f| has_wght_700(&f))
                .unwrap_or(false)
        } else {
            slot.info.variable_weight
        }
    }

    /// Best face of exactly `family` for the style, by CSS-like matching: bundled or
    /// caller-supplied faces before system ones (so a family the library ships never changes
    /// with the machine), then italic, then the closest weight (heavier preferred for bold,
    /// lighter for regular). A system face whose licence forbids embedding is skipped.
    fn match_family(&self, family: &str, bold: bool, italic: bool) -> Option<FaceId> {
        let target: i32 = if bold { 700 } else { 400 };
        let mut faces: Vec<(usize, &Slot)> = self
            .families
            .get(&family.to_lowercase())?
            .iter()
            .map(|&i| (i as usize, &self.slots[i as usize]))
            .collect();
        faces.sort_by_key(|(i, s)| {
            let w = s.info.weight as i32;
            let dist = if bold && w < target || !bold && w > target {
                (w - target).abs() + 1000
            } else {
                (w - target).abs()
            };
            (s.info.system, (s.info.italic != italic) as i32, dist, *i)
        });
        faces
            .into_iter()
            .map(|(i, _)| FaceId(i as u32))
            .find(|&id| self.embeddable(id))
    }

    /// Whether a PDF may embed a subset of the face: its `OS/2` `fsType` neither has
    /// Restricted License embedding (0x0002 alone) nor forbids subsetting (0x0100) or outline
    /// embedding (0x0200). Bundled and caller-supplied faces always count as embeddable; a
    /// system face is read once, on first use, and a refused one is logged.
    pub fn embeddable(&self, id: FaceId) -> bool {
        let Some(slot) = self.slots.get(id.0 as usize) else {
            return false;
        };
        if !slot.info.system {
            return true;
        }
        *slot.embeddable.get_or_init(|| {
            let Some((data, index)) = self.face_data(id) else {
                return false;
            };
            let ok = embedding_allowed(data, index);
            if !ok {
                tracing::info!(
                    family = %slot.info.family,
                    "installed font skipped: its licence does not allow embedding"
                );
            }
            ok
        })
    }

    /// The loaded, embeddable faces of `script`'s fallback list in the style, in list order
    /// (computed once per library; reads no font file except to check embedding rights of the
    /// best match of each listed family).
    fn script_candidates(&self, script: FallbackScript, bold: bool, italic: bool) -> Arc<[FaceId]> {
        let key = (script, bold, italic);
        if let Some(c) = self
            .script_faces
            .lock()
            .ok()
            .and_then(|m| m.get(&key).cloned())
        {
            return c;
        }
        let mut faces: Vec<FaceId> = Vec::new();
        for family in script.families() {
            if let Some(id) = self.match_family(family, bold, italic) {
                if !faces.contains(&id) {
                    faces.push(id);
                }
            }
        }
        let faces: Arc<[FaceId]> = faces.into();
        if let Ok(mut m) = self.script_faces.lock() {
            m.insert(key, Arc::clone(&faces));
        }
        faces
    }

    /// The first face of the `scripts`' fallback lists (in order) with glyphs for the whole
    /// grapheme `g`, else for its first character. Memoised per library, so each grapheme
    /// probes the listed faces once.
    pub(crate) fn script_fallback(
        &self,
        g: &str,
        scripts: &[FallbackScript],
        bold: bool,
        italic: bool,
    ) -> Option<FaceId> {
        if scripts.is_empty() {
            return None;
        }
        let key: ScriptKey = (scripts.to_vec(), bold, italic, g.to_string());
        if let Some(hit) = self
            .script_memo
            .lock()
            .ok()
            .and_then(|m| m.get(&key).copied())
        {
            return hit;
        }
        let candidates: Vec<FaceId> = scripts
            .iter()
            .flat_map(|s| self.script_candidates(*s, bold, italic).to_vec())
            .collect();
        let first: String = g.chars().take(1).collect();
        let found = candidates
            .iter()
            .copied()
            .find(|&f| self.covers(f, g))
            .or_else(|| candidates.iter().copied().find(|&f| self.covers(f, &first)));
        if let Ok(mut m) = self.script_memo.lock() {
            m.insert(key, found);
        }
        found
    }

    /// Whether `face` has a glyph for every drawn character of `g`.
    fn covers(&self, face: FaceId, g: &str) -> bool {
        let Some((data, index)) = self.face_data(face) else {
            return false;
        };
        let Ok(f) = rustybuzz::ttf_parser::Face::parse(data, index) else {
            return false;
        };
        g.chars()
            .filter(|c| !c.is_control() && !matches!(*c as u32, 0x200B..=0x200F | 0xFE00..=0xFE0F))
            .all(|c| f.glyph_index(c).is_some())
    }

    /// Resolves a requested family and style to a face, trying in order: the family's metric
    /// alias ([`DEFAULT_ALIASES`]), the family itself, its class or caller alias
    /// ([`CLASS_ALIASES`], [`FontLibrary::set_alias`]), a loaded family its name contains
    /// ("Bitstream Charter" is Charter), the class its name suggests
    /// ([`class_substitute`]), each fallback family, and the first loaded face. `None` only
    /// for an empty library.
    ///
    /// When the fallback families are not loaded either (a host with system fonts only), the
    /// common system families of the requested family's class come next (sans: Arial,
    /// Helvetica Neue, Helvetica, Segoe UI, …; serif: Times New Roman, Times, …; mono:
    /// Courier New, Courier, Menlo, Consolas, …), then the first loaded face that is not a
    /// symbol, emoji or last-resort face. An alias whose metric twin is missing tries the
    /// family the twin stands for (Carlito → Calibri, Caladea → Cambria, Liberation Sans →
    /// Arial, …).
    pub fn resolve(&self, family: &str, bold: bool, italic: bool) -> Option<ResolvedFont> {
        let face = self
            .named_face(family, bold, italic)
            .or_else(|| {
                self.fallback
                    .iter()
                    .find_map(|f| self.match_or_twin(f, bold, italic))
            })
            .or_else(|| self.system_class_face(family, bold, italic))
            .or_else(|| self.first_text_face())
            .or_else(|| (!self.slots.is_empty()).then_some(FaceId(0)))?;
        Some(self.style_face(face, bold, italic))
    }

    /// [`FontLibrary::match_family`], else the family a missing metric twin stands for.
    fn match_or_twin(&self, family: &str, bold: bool, italic: bool) -> Option<FaceId> {
        self.match_family(family, bold, italic).or_else(|| {
            let (_, office) = SYSTEM_TWINS
                .iter()
                .find(|(twin, _)| twin.eq_ignore_ascii_case(family))?;
            self.match_family(office, bold, italic)
        })
    }

    /// A common system family of `family`'s class (sans unless its aliases or name say
    /// serif or mono).
    fn system_class_face(&self, family: &str, bold: bool, italic: bool) -> Option<FaceId> {
        let key = family.to_lowercase();
        let hint = self
            .metric_aliases
            .get(&key)
            .or_else(|| self.aliases.get(&key))
            .map(|s| s.to_lowercase())
            .or_else(|| class_substitute(family).map(str::to_lowercase))
            .unwrap_or_default();
        let list = if hint.contains("mono") {
            SYSTEM_MONO
        } else if hint.contains("sans") || hint == "carlito" {
            SYSTEM_SANS
        } else if hint.contains("serif") || hint == "caladea" {
            SYSTEM_SERIF
        } else {
            SYSTEM_SANS
        };
        list.iter().find_map(|f| self.match_family(f, bold, italic))
    }

    /// The first loaded face whose family is not a symbol, emoji or last-resort face and
    /// that draws Latin letters.
    fn first_text_face(&self) -> Option<FaceId> {
        (0..self.slots.len() as u32)
            .map(FaceId)
            .filter(|&id| {
                let name = self.slots[id.0 as usize].info.family.to_lowercase();
                !NOT_TEXT_FACES.iter().any(|n| name.contains(n))
            })
            .take(64)
            .find(|&id| self.covers(id, "Aa"))
    }

    /// Whether `family` resolves by its name (itself, an alias, a family its name contains or
    /// a name hint) rather than to a fallback family.
    pub fn resolves_by_name(&self, family: &str) -> bool {
        self.named_face(family, false, false).is_some()
    }

    /// [`FontLibrary::resolve`] without the fallback families.
    fn named_face(&self, family: &str, bold: bool, italic: bool) -> Option<FaceId> {
        let exact = |name: &str| {
            self.metric_aliases
                .get(&name.to_lowercase())
                .and_then(|a| self.match_family(a, bold, italic))
                .or_else(|| self.match_or_twin(name, bold, italic))
        };
        let known = |name: &str| {
            let key = name.to_lowercase();
            self.families.contains_key(&key) || self.metric_aliases.contains_key(&key)
        };
        exact(family)
            .or_else(|| {
                let alias = self.aliases.get(&family.to_lowercase())?;
                self.match_or_twin(alias, bold, italic)
            })
            .or_else(|| exact(&partial_family(family, known)?))
            .or_else(|| self.match_or_twin(class_substitute(family)?, bold, italic))
    }

    /// How to draw `face` in the requested style (variable or synthetic bold, synthetic italic).
    pub fn style_face(&self, face: FaceId, bold: bool, italic: bool) -> ResolvedFont {
        let info = &self.slots[face.0 as usize].info;
        let face_bold = info.weight >= BOLD_WEIGHT;
        let (weight, wght, synthetic_bold) = if !bold || face_bold {
            (info.weight, None, false)
        } else if self.variable_weight(face) {
            (700, Some(700.0), false)
        } else {
            (700, None, true)
        };
        ResolvedFont {
            face,
            family: info.family.clone(),
            weight,
            italic: italic || info.italic,
            wght,
            synthetic_bold,
            synthetic_italic: italic && !info.italic,
        }
    }

    /// The fallback faces for a run whose primary face is `primary`, in order: the fallback
    /// families in the same style, then every other loaded face that is not a system face
    /// (probing those would read every font file on the machine for one missing character;
    /// system faces come in only through [`FontLibrary::script_fallback`]).
    pub(crate) fn fallback_chain(&self, primary: FaceId, bold: bool, italic: bool) -> Vec<FaceId> {
        let mut chain = vec![primary];
        for f in &self.fallback {
            if let Some(id) = self.match_family(f, bold, italic) {
                if !chain.contains(&id) {
                    chain.push(id);
                }
            }
        }
        for i in 0..self.slots.len() as u32 {
            if !self.slots[i as usize].info.system && !chain.contains(&FaceId(i)) {
                chain.push(FaceId(i));
            }
        }
        chain
    }
}

fn family_of(f: &fontdb::FaceInfo) -> &str {
    f.families
        .first()
        .map(|(n, _)| n.as_str())
        .unwrap_or(f.post_script_name.as_str())
}

/// `fsType` check of [`FontLibrary::embeddable`]; a face without `OS/2` is embeddable.
pub(crate) fn embedding_allowed(data: &[u8], index: u32) -> bool {
    use rustybuzz::ttf_parser::Permissions;
    let Ok(face) = rustybuzz::ttf_parser::Face::parse(data, index) else {
        return false;
    };
    let Some(os2) = face.tables().os2 else {
        return true;
    };
    os2.permissions() != Some(Permissions::Restricted)
        && os2.is_subsetting_allowed()
        && os2.is_outline_embedding_allowed()
}

fn has_wght_700(face: &rustybuzz::Face<'_>) -> bool {
    face.variation_axes()
        .into_iter()
        .any(|a| a.tag == Tag::from_bytes(b"wght") && a.max_value >= 700.0 && a.min_value <= 700.0)
}

/// Font metrics in points for one face at one size.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Metrics {
    pub ascent: f32,
    pub descent: f32,
    pub gap: f32,
    pub underline_pos: f32,
    pub underline_size: f32,
    pub strike_pos: f32,
    pub strike_size: f32,
}

impl Metrics {
    /// Metrics of `face` scaled to `size` points. `descent` and `underline_pos` are positive
    /// downward; `strike_pos` is positive upward from the baseline.
    pub fn of(face: &rustybuzz::Face<'_>, size: f32) -> Metrics {
        let k = size / face.units_per_em() as f32;
        let ul = face.underline_metrics();
        let st = face.strikeout_metrics();
        let ascent = face.ascender() as f32 * k;
        Metrics {
            ascent,
            descent: -(face.descender() as f32) * k,
            gap: face.line_gap() as f32 * k,
            underline_pos: ul.map(|m| -(m.position as f32) * k).unwrap_or(size * 0.1),
            underline_size: ul
                .map(|m| m.thickness as f32 * k)
                .unwrap_or(size * 0.05)
                .max(0.25),
            strike_pos: st.map(|m| m.position as f32 * k).unwrap_or(ascent * 0.3),
            strike_size: st
                .map(|m| m.thickness as f32 * k)
                .unwrap_or(size * 0.05)
                .max(0.25),
        }
    }
}
