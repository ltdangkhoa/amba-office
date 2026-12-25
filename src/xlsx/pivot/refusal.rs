//! Why a pivot table is not written. One table holds the codes a viewer words in its own
//! language, the values their sentences name, and the sentences the errors have always had. It
//! ships as `schema/pivot-refusals.v1.json` too, and a test keeps the two in step.
//!
//! An error stays a string, `pivot_<write>_refused[<short code>]: <sentence>`, as agents and the
//! command line read it. The code in its brackets is coarser than [`PivotRefusal::code`];
//! [`PivotRefusal::read`] gets the refusal back from such a string, wherever it has been.

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

/// A write of a pivot table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PivotWrite {
    /// The pivot is computed again from its source.
    Refresh,
    /// A new pivot.
    Create,
    /// The fields, the layout or the totals of a pivot change.
    Edit,
}

impl PivotWrite {
    /// `refresh`, `create` or `edit`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Refresh => "refresh",
            Self::Create => "create",
            Self::Edit => "edit",
        }
    }
}

/// Why a pivot cannot be refreshed, as versions before 0.10 had it. Nothing here gives or takes one.
#[deprecated(since = "0.10.0", note = "use `PivotRefusal` instead")]
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    /// The code in the brackets of the error (`date_grouping`, `calc_field`, …).
    pub code: &'static str,
    /// The Vietnamese sentence.
    pub notice: String,
}

#[allow(deprecated)]
impl Refusal {
    /// A refusal whose sentence names the feature (`what`) that is in the way.
    pub fn new(code: &'static str, what: &str) -> Self {
        Self {
            code,
            notice: format!("Pivot này dùng {what} — chưa làm mới được"),
        }
    }

    /// The error string: `pivot_refresh_refused[code]: notice`.
    pub fn message(&self) -> String {
        format!("pivot_refresh_refused[{}]: {}", self.code, self.notice)
    }
}

/// One line of the table behind [`PivotRefusal`].
struct Entry {
    code: &'static str,
    /// The code in the brackets of an error.
    short: &'static str,
    /// The values of the sentence; [`SENTENCE_ONLY`] among them is no parameter.
    values: &'static [&'static str],
    /// The sentence of each write that is refused so, with its values in braces.
    says: &'static [(PivotWrite, &'static str)],
}

/// The value that is in the sentence only, not in the parameters.
const SENTENCE_ONLY: &str = "name";

macro_rules! refusals {
    ($($(#[$doc:meta])+ $name:ident $code:literal $short:literal $({ $($value:ident),+ })? [ $($write:ident $says:expr),+ $(,)? ])+) => {
        /// Why a pivot table is not written, with the values the sentence names.
        #[derive(Clone, Debug, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum PivotRefusal {
            $($(#[$doc])+ $name $({ $(
                #[doc = concat!("The `", stringify!($value), "` of the sentence.")]
                $value: String
            ),+ })?),+
        }

        const TABLE: &[Entry] = &[$(Entry {
            code: $code,
            short: $short,
            values: &[$($(stringify!($value)),+)?],
            says: &[$((PivotWrite::$write, $says)),+],
        }),+];

        impl PivotRefusal {
            /// The stable code of the refusal, one of [`PivotRefusal::codes`].
            pub fn code(&self) -> &'static str {
                match self { $(Self::$name { .. } => $code),+ }
            }

            /// Every value of the sentence by its name.
            fn values(&self) -> Vec<(&'static str, &str)> {
                match self { $(Self::$name $({ $($value),+ })? => vec![$($((stringify!($value), $value.as_str())),+)?]),+ }
            }

            /// The refusal `code` with the values that `value` finds.
            fn build(code: &str, value: impl Fn(&str) -> Option<String>) -> Option<Self> {
                match code {
                    $($code => Some(Self::$name $({ $($value: value(stringify!($value))?),+ })?),)+
                    _ => None,
                }
            }
        }
    };
}

/// A pivot that uses something is not refreshed.
macro_rules! no_refresh {
    ($what:literal) => {
        concat!("Pivot này dùng ", $what, " — chưa làm mới được")
    };
}

/// A pivot that uses something is not changed.
macro_rules! no_edit {
    ($what:literal) => {
        concat!("Pivot này dùng ", $what, " — chưa sửa được")
    };
}

const TOO_BIG: &str = "Pivot vượt quá giới hạn của sheet (1.048.576 dòng × 16.384 cột)";
const FIELD_TWICE: &str = "Cột \"{field}\" chỉ đặt được ở một chỗ: Hàng, Cột hoặc Bộ lọc";
const AGGREGATE: &str = "Hàm tổng hợp \"{aggregate}\" chưa hỗ trợ (sum, count, average, min, max)";
const NEEDS_DATES: &str = "Nhóm theo năm/quý/tháng cần cột ngày — \"{field}\" không phải cột ngày";
const NEEDS_NUMBERS: &str = "Nhóm theo khoảng số cần cột số — \"{name}\" không phải cột số";
const GROUP_RANGE: &str = "Khoảng nhóm cần điểm đầu và bước là số nguyên, bước lớn hơn 0";
const UNKNOWN_FIELD: &str = "Không có cột \"{name}\" trong vùng nguồn";
const NO_ROWS: &str = "Chọn ít nhất một cột cho Hàng";
const NO_VALUES: &str = "Chọn ít nhất một cột cho Giá trị";

refusals! {
    /// Subtotals of a chosen function.
    CustomSubtotal "custom_subtotal" "custom_subtotal" [
        Refresh no_refresh!("tổng phụ tùy chỉnh"), Edit no_edit!("tổng phụ tùy chỉnh"),
    ]
    /// A value with a function that is not computed here.
    CustomAggregate "custom_aggregate" "custom_subtotal" [
        Refresh no_refresh!("hàm tổng hợp chưa hỗ trợ"), Edit no_edit!("hàm tổng hợp chưa hỗ trợ"),
    ]
    /// A calculated item.
    CalcItem "calc_item" "calc_item" [
        Refresh no_refresh!("mục tính toán"), Edit no_edit!("mục tính toán"),
    ]
    /// A calculated field.
    CalcField "calc_field" "calc_field" [
        Refresh no_refresh!("trường tính toán"), Edit no_edit!("trường tính toán"),
    ]
    /// Values shown as a percentage or another calculation.
    ShowAs "show_as" "show_as" [
        Refresh no_refresh!("hiển thị giá trị dạng %"), Edit no_edit!("hiển thị giá trị dạng %"),
    ]
    /// A label or value filter.
    ValueFilter "value_filter" "value_filter" [
        Refresh no_refresh!("bộ lọc nhãn / giá trị"), Edit no_edit!("bộ lọc nhãn / giá trị"),
    ]
    /// Items sorted by a value that cannot be told.
    ValueSort "value_sort" "value_sort" [
        Refresh no_refresh!("sắp xếp theo giá trị"), Edit no_edit!("sắp xếp theo giá trị"),
    ]
    /// Items grouped by hand in a way that is not read here.
    ItemGrouping "item_grouping" "item_grouping" [
        Refresh no_refresh!("nhóm mục"), Edit no_edit!("nhóm mục"),
    ]
    /// A date grouping that is not read here.
    DateGrouping "date_grouping" "date_grouping" [
        Refresh no_refresh!("nhóm ngày"), Edit no_edit!("nhóm ngày"),
    ]
    /// Dates grouped by several days.
    DateGroupingDays "date_grouping_days" "date_grouping" [
        Refresh no_refresh!("nhóm ngày theo nhiều ngày"), Edit no_edit!("nhóm ngày theo nhiều ngày"),
    ]
    /// A number grouping that is not read here.
    NumberGrouping "number_grouping" "number_grouping" [
        Refresh no_refresh!("nhóm số"), Edit no_edit!("nhóm số"),
    ]
    /// Several ranges consolidated.
    Consolidation "consolidation" "consolidation" [
        Refresh no_refresh!("nhiều vùng hợp nhất"), Edit no_edit!("nhiều vùng hợp nhất"),
    ]
    /// The data is not in this workbook.
    ExternalSource "external_source" "external_source" [
        Refresh no_refresh!("dữ liệu từ nguồn ngoài"), Edit no_edit!("dữ liệu từ nguồn ngoài"),
    ]
    /// A pivot without a value.
    NoDataField "no_data_field" "no_data_field" [
        Refresh no_refresh!("không có trường giá trị"), Edit no_edit!("không có trường giá trị"),
    ]
    /// The values are not the last field of their axis.
    ValuesPosition "values_position" "values_position" [
        Refresh no_refresh!("Giá trị không ở vị trí cuối"), Edit no_edit!("Giá trị không ở vị trí cuối"),
    ]
    /// The pivot is laid out in a way that is not written here.
    Layout "layout" "layout" [
        Refresh no_refresh!("bố cục chưa hỗ trợ"), Edit no_edit!("bố cục chưa hỗ trợ"),
    ]
    /// The source has other columns than the pivot.
    SourceChanged "source_changed" "source_changed" [
        Refresh no_refresh!("nguồn dữ liệu đã đổi cột"),
        Edit "Nguồn dữ liệu của pivot đã đổi cột — chưa sửa được",
    ]
    /// Group labels that cannot be written for the new data.
    GroupLabels "group_labels" "group_labels" [
        Refresh no_refresh!("nhãn nhóm chưa viết lại được"),
    ]
    /// The larger pivot would cover a cell with content.
    GrowthBlocked "growth_blocked" "growth_blocked" { cell } [
        Refresh "Pivot lớn hơn sẽ ghi đè lên ô {cell} có dữ liệu — hãy dọn chỗ rồi làm mới",
    ]
    /// The changed pivot cannot be laid out.
    LayoutEdit "layout_edit" "layout" [
        Edit "Bố cục pivot này chưa sửa được",
    ]
    /// A source column without a header.
    EmptyHeader "empty_header" "empty_header" { cell } [
        Create "Ô tiêu đề {cell} trống — mỗi cột nguồn cần một tên",
    ]
    /// Two source columns with one header.
    DuplicateHeader "duplicate_header" "duplicate_header" { field } [
        Create "Tiêu đề \"{field}\" bị trùng — mỗi cột nguồn cần một tên riêng",
    ]
    /// No row field.
    NoRows "no_rows" "no_rows" [Create NO_ROWS, Edit NO_ROWS]
    /// No value field.
    NoValues "no_values" "no_values" [Create NO_VALUES, Edit NO_VALUES]
    /// The pivot does not fit on a sheet.
    TooBig "too_big" "too_big" [Create TOO_BIG, Edit TOO_BIG]
    /// A field on two axes.
    FieldTwice "field_twice" "field_twice" { field } [Create FIELD_TWICE, Edit FIELD_TWICE]
    /// A function that is not offered.
    Aggregate "aggregate" "aggregate" { aggregate } [Create AGGREGATE, Edit AGGREGATE]
    /// A grouping by date of a column without dates.
    GroupNeedsDates "group_needs_dates" "group_needs_dates" { field } [
        Create NEEDS_DATES, Edit NEEDS_DATES,
    ]
    /// A group field as a value.
    ValueField "value_field" "value_field" { field } [
        Edit "\"{field}\" là trường nhóm — không đặt vào Giá trị được",
    ]
    /// A grouping that cannot change.
    GroupField "group_field" "group_field" { field } [
        Edit "Nhóm của \"{field}\" chưa đổi được",
    ]
    /// Another pivot uses the same cache.
    CacheShared "cache_shared" "cache_shared" [
        Edit "Pivot dùng chung bộ nhớ đệm với pivot khác — chưa đổi nhóm được",
    ]
    /// The pivot would lie over another one.
    OverlapPivot "overlap_pivot" "target_overlap" { pivot, range } [
        Create "Vùng đích chồng lên pivot {pivot} ({range}) — chọn chỗ trống khác",
        Edit "Pivot mới sẽ ghi đè dữ liệu — Vùng đích chồng lên pivot {pivot} ({range}) — chọn chỗ trống khác",
    ]
    /// The pivot would cover a cell with content.
    OverlapCell "overlap_cell" "target_overlap" { cell } [
        Create "Ô {cell} trong vùng đích đã có dữ liệu — chọn chỗ trống khác",
        Edit "Pivot mới sẽ ghi đè dữ liệu — Ô {cell} trong vùng đích đã có dữ liệu — chọn chỗ trống khác",
    ]
    /// The source names no sheet.
    Source "source" "source" [
        Create "Vùng nguồn cần ghi rõ sheet (Sheet!A1:D20) hoặc tên bảng",
    ]
    /// The source has no row below its headers.
    NoData "no_data" "no_data" [
        Create "Vùng nguồn cần một dòng tiêu đề và ít nhất một dòng dữ liệu",
    ]
    /// A field that is not in the source.
    UnknownField "unknown_field" "unknown_field" { name } [Create UNKNOWN_FIELD, Edit UNKNOWN_FIELD]
    /// A grouping by numbers of a column without numbers.
    GroupNeedsNumbers "group_needs_numbers" "group_needs_numbers" { name } [
        Create NEEDS_NUMBERS, Edit NEEDS_NUMBERS,
    ]
    /// A number grouping with a start or step that is not allowed.
    GroupRange "group_range" "group_range" [Create GROUP_RANGE, Edit GROUP_RANGE]
    /// A file type whose pivots are not written.
    Format "format" "format" [
        Refresh "chưa hỗ trợ làm mới pivot cho định dạng này",
        Create "chưa hỗ trợ tạo pivot cho định dạng này",
        Edit "chưa hỗ trợ sửa pivot cho định dạng này",
    ]
    /// The pivot's definition cannot be read.
    Unreadable "unreadable" "unreadable" [
        Refresh "Pivot này không đọc được — chưa làm mới được",
    ]
}

/// The values of `said`, a sentence made of `template`.
fn values_of(template: &str, said: &str) -> Option<Vec<(String, String)>> {
    let mut parts = template.split('{');
    let mut rest = said.strip_prefix(parts.next()?)?;
    // Each value's name, and the text after it.
    let parts: Vec<(&str, &str)> = parts.map(|p| p.split_once('}')).collect::<Option<_>>()?;
    let mut out = vec![];
    for (i, (name, after)) in parts.iter().enumerate().rev() {
        rest = rest.strip_suffix(*after)?;
        let start = match i.checked_sub(1).map(|k| parts[k].1) {
            Some(before) => rest.rfind(before)? + before.len(),
            None => 0,
        };
        out.push((name.to_string(), rest[start..].to_string()));
        rest = &rest[..start];
    }
    rest.is_empty().then_some(out)
}

impl PivotRefusal {
    /// Every code, with the writes refused so and the names of its parameters.
    pub fn codes() -> impl Iterator<Item = (&'static str, Vec<PivotWrite>, Vec<&'static str>)> {
        TABLE.iter().map(|e| {
            let fields = e.values.iter().copied().filter(|v| *v != SENTENCE_ONLY);
            let writes = e.says.iter().map(|s| s.0);
            (e.code, writes.collect(), fields.collect())
        })
    }

    fn entry(&self) -> &'static Entry {
        let code = self.code();
        TABLE
            .iter()
            .find(|e| e.code == code)
            .expect("every refusal is in the table")
    }

    /// The code in the brackets of [`message`](PivotRefusal::message). Several refusals share one.
    pub fn short_code(&self) -> &'static str {
        self.entry().short
    }

    /// The values a viewer's sentence for [`code`](PivotRefusal::code) names, by name.
    pub fn params(&self) -> Vec<(&'static str, &str)> {
        let mut v = self.values();
        v.retain(|(name, _)| *name != SENTENCE_ONLY);
        v
    }

    /// The Vietnamese sentence for the refused `write`; that of another write when this one is
    /// never refused so.
    pub fn notice(&self, write: PivotWrite) -> String {
        let says = self.entry().says;
        let template = says.iter().find(|s| s.0 == write).unwrap_or(&says[0]).1;
        let values = self.values();
        let mut parts = template.split('{');
        let mut out = parts.next().unwrap_or_default().to_string();
        for p in parts {
            let (name, after) = p.split_once('}').unwrap_or(("", p));
            out += values.iter().find(|v| v.0 == name).map_or("", |v| v.1);
            out += after;
        }
        out
    }

    /// The error string of the refused `write`: `pivot_<write>_refused[<short code>]: <notice>`.
    pub fn message(&self, write: PivotWrite) -> String {
        let (word, short) = (write.word(), self.short_code());
        format!("pivot_{word}_refused[{short}]: {}", self.notice(write))
    }

    /// The refusal in the error string `message`, whatever stands before it, and the write that
    /// was refused. `None` for any other error.
    pub fn read(message: &str) -> Option<(PivotWrite, Self)> {
        let (at, write, mark) = [PivotWrite::Refresh, PivotWrite::Create, PivotWrite::Edit]
            .into_iter()
            .filter_map(|w| {
                let mark = format!("pivot_{}_refused[", w.word());
                Some((message.find(&mark)?, w, mark.len()))
            })
            .min_by_key(|x| x.0)?;
        let (short, said) = message[at + mark..].split_once("]: ")?;
        TABLE.iter().filter(|e| e.short == short).find_map(|e| {
            let template = e.says.iter().find(|s| s.0 == write)?.1;
            let values = values_of(template, said)?;
            let value = |name: &str| values.iter().find(|v| v.0 == name).map(|v| v.1.clone());
            Some((write, Self::build(e.code, value)?))
        })
    }
}

/// `{code, params}`: `params` is an object of strings, empty when the sentence names nothing.
impl Serialize for PivotRefusal {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let params: std::collections::BTreeMap<_, _> = self.params().into_iter().collect();
        let mut out = s.serialize_struct("PivotRefusal", 2)?;
        out.serialize_field("code", self.code())?;
        out.serialize_field("params", &params)?;
        out.end()
    }
}

#[cfg(test)]
#[path = "tests_refusal.rs"]
mod tests;
