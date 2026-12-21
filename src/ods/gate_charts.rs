//! The chart range check of the `.ods` gate: after row, column or sheet edits, every cell
//! range of every chart object (`Object N/content.xml`) and every
//! `draw:notify-on-update-of-ranges` of `content.xml` must be the original range moved by
//! the batch's edits, read back through the converter's reference reader and moved by the
//! verifier's reference rules (not the save's writer); a range deleted whole must read
//! `#REF!`. A chart object may change in nothing else.

use quick_xml::events::Event;
use quick_xml::Reader;

use super::{content, Entries, SaveCheck};
use crate::ods::formula;
use crate::ods::save::charts::{is_object_content, CHART_ATTRS, NOTIFY_ATTR};
use crate::ods::save::of::split_addresses;
use crate::verifier::refs::{self, RefEdit};
use crate::xlsx::scope::{EditScope, Step};

/// One event of a chart object, with the range attributes left out of its attributes, and
/// the range values in order.
type Shape = (Vec<String>, Vec<(String, String)>);

/// The events of `xml` and the values of the attributes `attrs`, in document order; with
/// `shape`, the events themselves (range attributes left out).
fn read(xml: &[u8], attrs: &[&str], shape: bool) -> Option<Shape> {
    let mut r = Reader::from_reader(xml);
    let mut events = Vec::new();
    let mut ranges = Vec::new();
    loop {
        let ev = r.read_event().ok()?;
        match &ev {
            Event::Start(e) | Event::Empty(e) => {
                let mut kept = Vec::new();
                for a in e.attributes() {
                    let a = a.ok()?;
                    let k = a.key.as_ref().as_bytes();
                    let k = String::from_utf8_lossy(k).into_owned();
                    let v = quick_xml::escape::unescape(&a.value).ok()?.into_owned();
                    if attrs.contains(&k.as_str()) {
                        ranges.push((k, v));
                    } else if shape {
                        kept.push(format!("{k}={v}"));
                    }
                }
                if shape {
                    let open = matches!(ev, Event::Start(_));
                    let name = String::from_utf8_lossy(e.name().as_ref().as_bytes()).into_owned();
                    events.push(format!(
                        "<{name} {}{}",
                        kept.join(" "),
                        if open { ">" } else { "/>" }
                    ));
                }
            }
            Event::End(e) if shape => {
                events.push(format!(
                    "</{}>",
                    String::from_utf8_lossy(e.name().as_ref().as_bytes())
                ));
            }
            Event::Text(t) if shape => events.push(format!("t:{t:?}")),
            Event::Eof => break,
            other if shape => events.push(format!("{other:?}")),
            _ => {}
        }
    }
    Some((events, ranges))
}

/// One ODF address in A1 form, `None` when it is (or became) `#REF!`.
fn a1(address: &str) -> Result<Option<String>, String> {
    if address.contains("#REF!") {
        return Ok(None);
    }
    formula::reference(address).map(Some)
}

/// The original list moved by every edit, per address in A1 form (`None`: `#REF!`).
fn expected(list: &str, edits: &[&RefEdit]) -> Result<Vec<Option<String>>, String> {
    split_addresses(list)
        .iter()
        .map(|a| {
            let mut cur = a1(a)?;
            for e in edits {
                cur = cur
                    .map(|r| refs::edit_formula(&r, e, None))
                    .filter(|r| !r.contains("#REF!"));
            }
            Ok(cur)
        })
        .collect()
}

/// Whether the output list `got` holds the `want` ranges.
fn holds(got: &str, want: &[Option<String>]) -> bool {
    let got = split_addresses(got);
    got.len() == want.len()
        && got.iter().zip(want).all(|(g, w)| match (a1(g), w) {
            (Ok(None), None) => true,
            (Ok(Some(g)), Some(w)) => g.eq_ignore_ascii_case(w),
            _ => false,
        })
}

fn compare(
    what: &str,
    a: &[(String, String)],
    b: &[(String, String)],
    edits: &[&RefEdit],
    r: &mut SaveCheck,
) {
    if a.len() != b.len() || a.iter().zip(b).any(|(x, y)| x.0 != y.0) {
        return r.fail(format!("charts: the ranges of {what} changed in number"));
    }
    for ((k, old), (_, new)) in a.iter().zip(b) {
        match expected(old, edits) {
            Ok(want) if holds(new, &want) => {}
            Ok(_) => r.fail(format!(
                "charts: {k} of {what} is {new}, not {old} moved by the edit"
            )),
            Err(e) => r.fail(format!("charts: {k} of {what} ({old}) cannot be read: {e}")),
        }
    }
}

/// Checks the chart ranges of the output `b` against the original `a` and the edits.
pub(super) fn check(a: &Entries, b: &Entries, scope: &EditScope, r: &mut SaveCheck) {
    let edits: Vec<&RefEdit> = scope
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Edit(e) => Some(e),
            _ => None,
        })
        .collect();
    for (name, old) in a.iter().filter(|(n, _)| is_object_content(n)) {
        let Some((_, new)) = b.iter().find(|(n, _)| n == name) else {
            continue;
        };
        if !crate::ods::xtree::contains(old, b"<chart:chart") {
            if old != new {
                r.fail(format!("package: {name} changed"));
            }
            continue;
        }
        match (read(old, &CHART_ATTRS, true), read(new, &CHART_ATTRS, true)) {
            (Some((ea, ra)), Some((eb, rb))) => {
                if ea != eb {
                    r.fail(format!("charts: {name} changed beyond its ranges"));
                }
                compare(name, &ra, &rb, &edits, r);
            }
            _ => r.fail(format!("charts: {name} cannot be read")),
        }
    }
    if let (Some(x), Some(y)) = (content(a), content(b)) {
        // Only the notification ranges: the rest of content.xml has its own checks.
        if crate::ods::xtree::contains(x, NOTIFY_ATTR.as_bytes()) {
            match (
                read(x, &[NOTIFY_ATTR], false),
                read(y, &[NOTIFY_ATTR], false),
            ) {
                (Some((_, ra)), Some((_, rb))) => compare("content.xml", &ra, &rb, &edits, r),
                _ => r.fail("charts: content.xml cannot be read"),
            }
        }
    }
}
