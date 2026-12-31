//! What a host of huge files uses: their size told before they are read, the first slides
//! before the rest, and reads that are given up.

use std::io::{Cursor, Read, Write};
use std::time::{Duration, Instant};

use amba_office::docx::toc::layout_fresh;
use amba_office::docx_layout::{layout_document, layout_docx, LayoutOptions};
use amba_office::gauge::{deck_slides, document_xml_bytes};
use amba_office::pptx_layout::{layout_pptx, layout_pptx_first, SlideOptions};
use amba_office::preview::Cancel;
use amba_office::stop::{Stop, Stopped};
use amba_office::text::FontLibrary;

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn package(parts: &[(String, String)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, text) in parts {
        zip.start_file(name.as_str(), options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn rels(of: &[(String, &str, String)]) -> String {
    let mut out = String::from(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (id, kind, target) in of {
        out += &format!("<Relationship Id=\"{id}\" Type=\"{REL}/{kind}\" Target=\"{target}\"/>");
    }
    out + "</Relationships>"
}

fn root(main: &str) -> (String, String) {
    let to_main = ("rId1".to_string(), "officeDocument", main.to_string());
    ("_rels/.rels".into(), rels(&[to_main]))
}

fn types() -> (String, String) {
    let types = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
                 <Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>";
    ("[Content_Types].xml".into(), types.into())
}

fn document(body: &str) -> Vec<u8> {
    let xml = format!(
        "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:body>{body}<w:sectPr><w:pgSz w:w=\"8000\" w:h=\"9000\"/></w:sectPr></w:body>\
         </w:document>"
    );
    let main = "word/document.xml".to_string();
    package(&[types(), root(&main), (main, xml)])
}

fn paragraphs(n: usize) -> String {
    let one =
        |i| format!("<w:p><w:r><w:t>Paragraph {i} of a long text, with words.</w:t></w:r></w:p>");
    (0..n).map(one).collect()
}

fn deck(slides: usize) -> Vec<u8> {
    let ns = format!(
        "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{REL}\""
    );
    let main = "ppt/presentation.xml".to_string();
    let ids: String = (0..slides)
        .map(|i| format!("<p:sldId id=\"{}\" r:id=\"rId{i}\"/>", 256 + i))
        .collect();
    let presentation = format!(
        "<p:presentation {ns}><p:sldIdLst>{ids}</p:sldIdLst>\
         <p:sldSz cx=\"9144000\" cy=\"6858000\"/></p:presentation>"
    );
    let targets: Vec<_> = (0..slides)
        .map(|i| (format!("rId{i}"), "slide", format!("slides/slide{i}.xml")))
        .collect();
    let mut parts = vec![
        types(),
        root(&main),
        (main, presentation),
        ("ppt/_rels/presentation.xml.rels".into(), rels(&targets)),
    ];
    for i in 0..slides {
        let slide = format!(
            "<p:sld {ns}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"T\"/>\
             <p:cNvSpPr/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm>\
             <a:off x=\"0\" y=\"0\"/><a:ext cx=\"5000000\" cy=\"900000\"/></a:xfrm></p:spPr>\
             <p:txBody><a:bodyPr/><a:p><a:r><a:t>Slide {i}</a:t></a:r></a:p></p:txBody></p:sp>\
             </p:spTree></p:cSld></p:sld>"
        );
        parts.push((format!("ppt/slides/slide{i}.xml"), slide));
    }
    package(&parts)
}

#[test]
fn the_first_slides_are_those_of_the_whole_deck() {
    let (bytes, fonts) = (deck(30), FontLibrary::bundled());
    let options = SlideOptions::default();
    let whole = layout_pptx(&bytes, &fonts, &options).unwrap();
    assert_eq!(whole.slides.len(), 30);

    let first = layout_pptx_first(&bytes, &fonts, &options, 4).unwrap();
    assert_eq!((first.complete, first.count), (false, 30));
    assert_eq!(first.deck.slides, whole.slides[..4]);
    assert_eq!(first.deck.slides[3].title, "Slide 3");
    assert!(!first.deck.truncated);

    for n in [30, 31] {
        let all = layout_pptx_first(&bytes, &fonts, &options, n).unwrap();
        assert!(all.complete);
        assert_eq!(all.deck, whole);
    }
    // The limit of the options counts, not what the file lists.
    let few = SlideOptions {
        max_slides: 10,
        ..SlideOptions::default()
    };
    let first = layout_pptx_first(&bytes, &fonts, &few, 4).unwrap();
    assert_eq!((first.complete, first.count), (false, 10));
    assert!(first.deck.truncated);
}

#[test]
fn a_size_is_told_before_the_file_is_read() {
    assert_eq!(deck_slides(&deck(0)), Ok(0));
    assert_eq!(deck_slides(&deck(123)), Ok(123));

    let bytes = document(&paragraphs(1000));
    let size = document_xml_bytes(&bytes, u64::MAX).unwrap();
    assert!(size > 60_000, "{size}");
    assert_eq!(document_xml_bytes(&bytes, size), Ok(size));
    assert!(document_xml_bytes(&bytes, 100).unwrap() > 100);

    assert!(document_xml_bytes(b"no package", 1).is_err());
    assert!(deck_slides(b"no package").is_err());
}

/// `bytes` with its part `name` as `change` makes it; `None` leaves it out.
fn with_part(bytes: &[u8], name: &str, change: impl Fn(String) -> Option<String>) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut parts = Vec::new();
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        let mut text = String::new();
        part.read_to_string(&mut text).unwrap();
        let of = part.name().unwrap().to_string();
        let text = if of == name { change(text) } else { Some(text) };
        parts.extend(text.map(|t| (of, t)));
    }
    package(&parts)
}

#[test]
fn what_is_measured_is_what_the_reader_reads() {
    let fonts = FontLibrary::bundled();
    let (doc, slides) = (document(&paragraphs(100)), deck(12));
    let size = document_xml_bytes(&doc, u64::MAX).unwrap();
    let doc_is_measured = |bytes: &[u8], why: &str| {
        assert!(
            layout_docx(bytes, &fonts, &LayoutOptions::default()).is_ok(),
            "{why}"
        );
        assert_eq!(document_xml_bytes(bytes, u64::MAX), Ok(size), "{why}");
    };
    let deck_is_measured = |bytes: &[u8], why: &str| {
        let read = layout_pptx(bytes, &fonts, &SlideOptions::default()).unwrap();
        assert_eq!(read.slides.len(), 12, "{why}");
        assert_eq!(deck_slides(bytes), Ok(12), "{why}");
    };
    let rels = "_rels/.rels";
    for before in ["./", "/", "//", "x/../", "../"] {
        let to = |t: String| Some(t.replace("Target=\"", &format!("Target=\"{before}")));
        doc_is_measured(&with_part(&doc, rels, to), before);
        deck_is_measured(&with_part(&slides, rels, to), before);
    }
    doc_is_measured(&with_part(&doc, rels, |_| None), "no relationships");
    deck_is_measured(&with_part(&slides, rels, |_| None), "no relationships");
    // One that is not where relationships stand is none.
    let wrapped = |t: String| {
        let other = "<Other><Relationship Type=\"x/officeDocument\" Target=\"other.xml\"/></Other>";
        Some(t.replace("<Relationship ", &format!("{other}<Relationship ")))
    };
    doc_is_measured(&with_part(&doc, rels, wrapped), "nested");
    // The sections of a deck name its slides again.
    let sections = |t: String| {
        let list = "<p:extLst><p:ext><p14:sectionLst xmlns:p14=\"urn:p14\"><p14:section>\
                    <p14:sldIdLst><p14:sldId id=\"256\"/><p14:sldId id=\"257\"/></p14:sldIdLst>\
                    </p14:section></p14:sectionLst></p:ext></p:extLst></p:presentation>";
        Some(t.replace("</p:presentation>", list))
    };
    deck_is_measured(
        &with_part(&slides, "ppt/presentation.xml", sections),
        "sections",
    );
}

#[test]
fn a_package_that_declares_less_than_it_has_is_counted() {
    let mut bytes = document(&paragraphs(1000));
    let size = document_xml_bytes(&bytes, u64::MAX).unwrap() as u32;
    // The size stands in the directory, and may stand in front of the entry.
    let mut changed = 0;
    for at in 0..bytes.len() - 4 {
        if bytes[at..at + 4] == size.to_le_bytes() {
            bytes[at..at + 4].copy_from_slice(&500u32.to_le_bytes());
            changed += 1;
        }
    }
    assert!(changed > 0);
    let told = document_xml_bytes(&bytes, 1000);
    assert!(told.is_err() || told.is_ok_and(|n| n > 1000));
}

#[test]
fn a_document_read_once_is_laid_out_as_one_that_is_kept() {
    let row = "<w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr>";
    let table =
        format!("<w:tbl><w:tblGrid><w:gridCol w:w=\"3000\"/></w:tblGrid>{row}{row}</w:tbl>");
    let section =
        "<w:p><w:pPr><w:sectPr><w:pgSz w:w=\"6000\" w:h=\"5000\"/></w:sectPr></w:pPr></w:p>";
    let body = format!("{}{table}{section}{}", paragraphs(60), paragraphs(60));
    let (bytes, fonts) = (document(&body), FontLibrary::bundled());
    for markup in [false, true] {
        let options = LayoutOptions {
            markup,
            ..LayoutOptions::default()
        };
        let mut open = amba_office::docx::Document::open(bytes.clone()).unwrap();
        let kept = layout_document(&mut open, &fonts, &options).unwrap();
        assert!(kept.pages.len() > 3);
        // It can be read again.
        assert_eq!(layout_document(&mut open, &fonts, &options).unwrap(), kept);
        assert_eq!(layout_docx(&bytes, &fonts, &options).unwrap(), kept);
        assert_eq!(layout_fresh(&bytes, &fonts, &options).unwrap().0, kept);
    }
}

/// The shortest of three runs: a shared machine may pause in the middle of any one of them.
fn shortest(run: impl Fn()) -> Duration {
    let times = (0..3).map(|_| {
        let started = Instant::now();
        run();
        started.elapsed()
    });
    times.min().unwrap()
}

/// Runs `read` whole, then with a deadline and with a token cancelled meanwhile: both end well
/// before the whole does.
fn is_given_up<T>(read: impl Fn() -> T) {
    let whole = shortest(|| assert!(Stop::new().run(&read).is_ok()));
    let soon = whole / 10;

    let took = shortest(|| {
        let stop = Stop::new().with_deadline(Instant::now() + soon);
        assert_eq!(stop.run(&read).err(), Some(Stopped::TimedOut));
    });
    assert!(took < whole * 8 / 10, "{took:?} of {whole:?}");

    // On a busy machine the thread that cancels may wake when the read is over: such a run says
    // nothing and is made again. A read that goes on long after the call is a failure.
    let mut times = Vec::new();
    for _ in 0..20 {
        let (cancel, started) = (Cancel::new(), Instant::now());
        let stop = Stop::new().with_cancel(cancel.clone());
        let (told, ended, called) = std::thread::scope(|s| {
            let caller = s.spawn(|| {
                std::thread::sleep(soon);
                cancel.cancel();
                Instant::now()
            });
            let told = stop.run(&read).err();
            (told, Instant::now(), caller.join().unwrap())
        });
        if told.is_none() {
            let after = ended.saturating_duration_since(called);
            assert!(after < whole / 4, "read on for {after:?} of {whole:?}");
            continue;
        }
        assert_eq!(told, Some(Stopped::Cancelled));
        times.push(ended - started);
        if times.len() == 3 {
            break;
        }
    }
    let took = *times.iter().min().expect("no run was cancelled in time");
    assert!(took < whole * 8 / 10, "{took:?} of {whole:?}");
    let cancel = Cancel::new();
    cancel.cancel();
    let stop = Stop::new().with_cancel(cancel);
    // Cancelled before it starts: nothing is read.
    let read_anyway = std::cell::Cell::new(false);
    assert!(stop.run(|| read_anyway.set(true)).is_err());
    assert!(!read_anyway.get());
}

#[test]
fn a_long_text_is_given_up() {
    let (bytes, fonts) = (document(&paragraphs(20_000)), FontLibrary::bundled());
    is_given_up(|| layout_fresh(&bytes, &fonts, &LayoutOptions::default()).is_ok());
}

#[test]
fn a_document_that_is_one_table_is_given_up() {
    let rows: String = (0..8_000)
        .map(|i| format!("<w:tr><w:tc>{}</w:tc></w:tr>", paragraphs(1 + i % 2)))
        .collect();
    let table = format!("<w:tbl><w:tblGrid><w:gridCol w:w=\"5000\"/></w:tblGrid>{rows}</w:tbl>");
    let (bytes, fonts) = (document(&table), FontLibrary::bundled());
    is_given_up(|| layout_docx(&bytes, &fonts, &LayoutOptions::default()).is_ok());
}

#[test]
fn a_long_deck_is_given_up() {
    let (bytes, fonts) = (deck(1500), FontLibrary::bundled());
    is_given_up(|| layout_pptx(&bytes, &fonts, &SlideOptions::default()).is_ok());
}

#[test]
fn a_deadline_that_is_far_changes_nothing() {
    let (bytes, fonts) = (document(&paragraphs(200)), FontLibrary::bundled());
    let read = || layout_docx(&bytes, &fonts, &LayoutOptions::default()).unwrap();
    let stop = Stop::new().with_deadline(Instant::now() + Duration::from_secs(600));
    assert_eq!(stop.run(read), Ok(read()));
}
