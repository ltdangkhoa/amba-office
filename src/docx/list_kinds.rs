//! Numbered list kinds of the Word page view's numbering picker (WIL1 of M122): "1. 2. 3.",
//! the legal outline "1. / 1.1. / 1.1.1.", "a) b) c)", "i) ii) iii)" and "I. II.". Each kind is
//! a nine-level `w:abstractNum` written the way Word writes its library lists; a kind reads back
//! from a definition's first two levels (`numFmt` and `lvlText`), so a document that already
//! defines the kind reuses its definition instead of getting a duplicate.

use crate::verifier::xml::El;
use serde::{Deserialize, Serialize};

use super::{attr, child_val, Document};

/// One numbered list kind of the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberKind {
    /// 1. 2. 3. (deeper levels a. i. 1. …).
    Decimal,
    /// 1. / 1.1. / 1.1.1. (hợp đồng clauses).
    Legal,
    /// a) b) c)
    LetterParen,
    /// i) ii) iii)
    RomanParen,
    /// I. II. III.
    UpperRoman,
}

/// Word's hybrid list levels below the first: a. i. 1. repeating, each 720 twips deeper.
const CYCLE: [&str; 3] = ["decimal", "lowerLetter", "lowerRoman"];

/// Word's legal outline indents (left, hanging) per level, twips.
const LEGAL_IND: [(u32, u32); 9] = [
    (360, 360),
    (792, 432),
    (1224, 504),
    (1728, 648),
    (2232, 792),
    (2736, 936),
    (3240, 1080),
    (3744, 1224),
    (4320, 1440),
];

impl NumberKind {
    /// (`numFmt`, `lvlText`, left, hanging) of level `i` (0–8).
    fn level(self, i: u32) -> (&'static str, String, u32, u32) {
        if self == NumberKind::Legal {
            let text: String = (1..=i + 1).map(|k| format!("%{k}.")).collect();
            let (left, hanging) = LEGAL_IND[i as usize];
            return ("decimal", text, left, hanging);
        }
        let left = 720 * (i + 1);
        if i == 0 {
            let (fmt, text) = match self {
                NumberKind::LetterParen => ("lowerLetter", "%1)"),
                NumberKind::RomanParen => ("lowerRoman", "%1)"),
                NumberKind::UpperRoman => ("upperRoman", "%1."),
                _ => ("decimal", "%1."),
            };
            return (fmt, text.into(), left, 360);
        }
        (CYCLE[(i % 3) as usize], format!("%{}.", i + 1), left, 360)
    }

    /// The `w:abstractNum` of this kind with id `id`.
    pub(super) fn abstract_num(self, id: u32) -> El {
        let multi = if self == NumberKind::Legal {
            "multilevel"
        } else {
            "hybridMultilevel"
        };
        let mut abs = El::new("w:abstractNum")
            .with_attr("w:abstractNumId", &id.to_string())
            .with_child(El::new("w:multiLevelType").with_attr("w:val", multi));
        for i in 0..=super::owner_list::MAX_LEVEL {
            let (fmt, text, left, hanging) = self.level(i);
            abs = abs.with_child(
                El::new("w:lvl")
                    .with_attr("w:ilvl", &i.to_string())
                    .with_child(El::new("w:start").with_attr("w:val", "1"))
                    .with_child(El::new("w:numFmt").with_attr("w:val", fmt))
                    .with_child(El::new("w:lvlText").with_attr("w:val", &text))
                    .with_child(El::new("w:lvlJc").with_attr("w:val", "left"))
                    .with_child(
                        El::new("w:pPr").with_child(
                            El::new("w:ind")
                                .with_attr("w:left", &left.to_string())
                                .with_attr("w:hanging", &hanging.to_string()),
                        ),
                    ),
            );
        }
        abs
    }

    /// The kind an `w:abstractNum` defines, if it is one of the picker's.
    pub(super) fn of_abstract(abs: &El) -> Option<NumberKind> {
        let lvl = |i: &str| {
            abs.els()
                .find(|l| l.local() == "lvl" && attr(l, "ilvl") == Some(i))
                .map(|l| (child_val(l, "numFmt"), child_val(l, "lvlText")))
        };
        let (fmt, text) = lvl("0")?;
        let kind = match (fmt?.as_str(), text?.as_str()) {
            ("decimal", "%1.") => {
                let legal = lvl("1").is_some_and(|(f, t)| {
                    f.as_deref() == Some("decimal") && t.as_deref() == Some("%1.%2.")
                });
                if legal {
                    NumberKind::Legal
                } else {
                    NumberKind::Decimal
                }
            }
            ("lowerLetter", "%1)") => NumberKind::LetterParen,
            ("lowerRoman", "%1)") => NumberKind::RomanParen,
            ("upperRoman", "%1.") => NumberKind::UpperRoman,
            _ => return None,
        };
        Some(kind)
    }
}

/// The main document's numbering part, when it has one.
pub(super) fn numbering_part(doc: &mut Document) -> Option<String> {
    let main = doc.main.clone();
    doc.rels_of(&main)
        .ok()?
        .into_iter()
        .find(|r| r.kind == "numbering" && !r.external && doc.has_part(&r.target))
        .map(|r| r.target)
}

/// The abstract definition id of `w:num` `num_id` in the numbering part `root`.
fn abstract_of(root: &El, num_id: &str) -> Option<String> {
    root.els()
        .find(|e| e.local() == "num" && attr(e, "numId") == Some(num_id))
        .and_then(|n| child_val(n, "abstractNumId"))
}

/// The kind of the list `num_id` (None for a list the picker does not offer).
pub(super) fn kind_of_num(doc: &mut Document, num_id: &str) -> Option<NumberKind> {
    let part = numbering_part(doc)?;
    let root = &doc.doc(&part).ok()?.root;
    let abs = abstract_of(root, num_id)?;
    root.els()
        .find(|e| e.local() == "abstractNum" && attr(e, "abstractNumId") == Some(abs.as_str()))
        .and_then(NumberKind::of_abstract)
}

/// The `w:num` ids of the numbering part `root` whose definition is of `kind`, in file order.
pub(super) fn nums_of_kind(root: &El, kind: NumberKind) -> Vec<String> {
    let abs: Vec<&str> = root
        .els()
        .filter(|e| e.local() == "abstractNum")
        .filter(|a| NumberKind::of_abstract(a) == Some(kind))
        .filter_map(|a| attr(a, "abstractNumId"))
        .collect();
    root.els()
        .filter(|e| e.local() == "num")
        .filter(|n| child_val(n, "abstractNumId").is_some_and(|a| abs.contains(&a.as_str())))
        .filter_map(|n| attr(n, "numId").map(String::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [NumberKind; 5] = [
        NumberKind::Decimal,
        NumberKind::Legal,
        NumberKind::LetterParen,
        NumberKind::RomanParen,
        NumberKind::UpperRoman,
    ];

    #[test]
    fn every_kind_reads_back_from_its_own_definition() {
        for k in ALL {
            assert_eq!(
                NumberKind::of_abstract(&k.abstract_num(3)),
                Some(k),
                "{k:?}"
            );
        }
    }

    #[test]
    fn legal_levels_join_the_parent_numbers() {
        let (fmt, text, left, hanging) = NumberKind::Legal.level(2);
        assert_eq!(
            (fmt, text.as_str(), left, hanging),
            ("decimal", "%1.%2.%3.", 1224, 504)
        );
    }

    #[test]
    fn letter_lists_go_on_with_word_levels_below_the_first() {
        assert_eq!(NumberKind::LetterParen.level(0).1, "%1)");
        assert_eq!(NumberKind::LetterParen.level(1).0, "lowerLetter");
        assert_eq!(NumberKind::LetterParen.level(3).0, "decimal");
    }
}
