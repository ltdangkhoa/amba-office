//! A deck whose slides move, for tests: transitions, animations, a sound and a film.

use crate::edit_pptx::edit_pptx_bytes;
use crate::opc::relative_target;
use crate::verifier::xml::{parse, El, Node};
use serde_json::json;

use super::apply::Inputs;
use super::neutral::template_bytes;
use super::ops::parse_ops;
use super::shapes::{kind, next_id, shape_id, sp_tree, sp_tree_mut};
use super::test_support::png;
use super::Deck;

/// The film's part.
pub const FILM: &str = "ppt/media/film1.mp4";
/// The part of the sound of the first slide's transition.
pub const SOUND: &str = "ppt/media/sound1.wav";

/// The link that lets a click play a film. It leads nowhere, so its id is empty.
pub const PLAY: &str = r#"<a:hlinkClick r:id="" action="ppaction://media"/>"#;
/// The link of a button that shows the next slide.
pub const NEXT: &str =
    r#"<a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=nextslide"/>"#;

const MEDIA_REL: &str = "http://schemas.microsoft.com/office/2007/relationships/media";

/// The deck and the shapes in it.
///
/// Slide 1 changes with a transition only newer programs know, its fallback and a sound. The
/// third paragraph of its body, its picture and its film are animated; it has a table and a
/// chart that are not. Slide 2 has a plain transition; its empty body and a shape in a group are
/// animated. Slide 3 does not move.
pub struct MotionDeck {
    /// The file.
    pub bytes: Vec<u8>,
    /// The parts of the slides.
    pub slides: Vec<String>,
    /// The body of slide 1: "Một", "Hai", "Ba".
    pub body: u32,
    /// The picture on slide 1.
    pub picture: u32,
    /// The film on slide 1. Without a button it is the shape with the highest id.
    pub film: u32,
    /// The button on slide 1 with the text "Tiếp", when the deck has things to click on.
    pub button: Option<u32>,
    /// The table on slide 1.
    pub table: u32,
    /// The chart on slide 1.
    pub chart: u32,
    /// The empty body of slide 2.
    pub empty: u32,
    /// The group on slide 2.
    pub group: u32,
    /// The animated shape in it.
    pub member: u32,
}

/// The nodes of `xml`, which may use the prefixes `a`, `p` and `r`.
fn nodes(xml: &str) -> Vec<Node> {
    let whole = format!(
        r#"<x xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{xml}</x>"#
    );
    parse(whole.as_bytes()).unwrap().root.children
}

fn id_of(root: &El, what: &str) -> u32 {
    let mut shapes = sp_tree(root).unwrap().els();
    let found = shapes.find(|e| shape_id(e).is_some() && kind(e) == what);
    shape_id(found.unwrap_or_else(|| panic!("no {what}"))).unwrap()
}

/// A click that lets the target `on` appear; its four time nodes count from `n`.
fn appears(n: u32, on: &str) -> String {
    let (b, c, d) = (n + 1, n + 2, n + 3);
    let now = r#"<p:stCondLst><p:cond delay="0"/></p:stCondLst>"#;
    format!(
        r#"<p:par><p:cTn id="{n}" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{b}" fill="hold">{now}<p:childTnLst><p:par><p:cTn id="{c}" presetID="1" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="clickEffect">{now}<p:childTnLst><p:set><p:cBhvr><p:cTn id="{d}" dur="1" fill="hold">{now}</p:cTn><p:tgtEl>{on}</p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#
    )
}

fn shape(id: u32) -> String {
    format!(r#"<p:spTgt spid="{id}"/>"#)
}

/// The timing tree with these clicks, the time nodes `more` beside them, and the text `built` by
/// paragraphs or as a whole.
fn timing(clicks: &[String], more: &str, (built, how): (u32, &str)) -> String {
    let clicks = clicks.concat();
    let on_slide = |evt: &str| {
        format!(r#"<p:cond evt="{evt}" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>"#)
    };
    let (back, on) = (on_slide("onPrev"), on_slide("onNext"));
    format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{clicks}</p:childTnLst></p:cTn><p:prevCondLst>{back}</p:prevCondLst><p:nextCondLst>{on}</p:nextCondLst></p:seq>{more}</p:childTnLst></p:cTn></p:par></p:tnLst><p:bldLst><p:bldP spid="{built}" grpId="0"{how}/></p:bldLst></p:timing>"#
    )
}

/// The deck. `clickable`: the film has the link [`PLAY`], as films usually have, and slide 1 a
/// button with the link [`NEXT`].
pub fn motion_deck(clickable: bool) -> MotionDeck {
    let ops = parse_ops(&json!([
        { "op": "add_slide", "layout": "Title and Content", "title": "Chuyển động", "body": ["Một", "Hai", "Ba"], "notes": "n1" },
        { "op": "add_slide", "layout": "Title and Content", "title": "Nhóm", "body": ["x"] },
        { "op": "add_slide", "layout": "Title Only", "title": "Cuối" },
        { "op": "add_picture", "slide": 1, "image": "a.png", "x": 100000, "y": 200000, "cx": 2000000, "cy": 1000000 },
        { "op": "add_table", "slide": 1, "rows": [["a", "b"], ["c", "d"]], "centered": true },
        { "op": "add_chart", "slide": 1, "type": "column", "categories": ["x", "y"], "series": [{ "name": "A", "values": [1, 2] }], "centered": true }
    ]))
    .unwrap();
    let media = [("a.png".to_string(), png())];
    let inputs = Inputs {
        media: &media,
        limit: None,
    };
    let still = edit_pptx_bytes(&template_bytes().unwrap(), &ops, &inputs, true).unwrap();

    let mut deck = Deck::open(still.bytes).unwrap();
    let slides: Vec<String> = deck.slides().unwrap().into_iter().map(|s| s.part).collect();
    let (one, two) = (&slides[0], &slides[1]);
    for part in [one, two] {
        assert_eq!(deck.r_prefix(part).unwrap(), "r");
    }

    deck.put_raw(FILM, b"\0\0\0\x18ftypmp42 a film".to_vec());
    deck.put_raw(SOUND, b"RIFF\x04\0\0\0WAVE".to_vec());
    deck.ensure_default_content_type("mp4", "video/mp4")
        .unwrap();
    deck.ensure_default_content_type("wav", "audio/wav")
        .unwrap();
    let (poster, _) = deck.media_part(&[png(), vec![1]].concat()).unwrap();
    let poster = deck.image_rel(one, &poster).unwrap();
    let to_film = relative_target(one, FILM);
    let link = deck.add_rel(one, "video", &to_film).unwrap();
    let embed = deck.add_rel_typed(one, MEDIA_REL, &to_film).unwrap();
    let sound = deck
        .add_rel(one, "audio", &relative_target(one, SOUND))
        .unwrap();

    let root = &mut deck.doc(one).unwrap().root;
    let (body, picture) = (id_of(root, "placeholder"), id_of(root, "picture"));
    let (table, chart) = (id_of(root, "table"), id_of(root, "chart"));
    let film = next_id(root);
    let play = if clickable { PLAY } else { "" };
    let shown = nodes(&format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{film}" name="Film">{play}</p:cNvPr><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr><a:videoFile r:link="{link}"/><p:extLst><p:ext uri="{{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}}"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:embed="{embed}"/></p:ext></p:extLst></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="{poster}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="3000000" y="200000"/><a:ext cx="2000000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    ));
    sp_tree_mut(root).unwrap().children.extend(shown);
    let button = clickable.then_some(film + 1);
    if let Some(id) = button {
        let next = nodes(&format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Next">{NEXT}</p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="6000000" y="200000"/><a:ext cx="900000" cy="400000"/></a:xfrm><a:prstGeom prst="actionButtonForwardNext"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Tiếp</a:t></a:r></a:p></p:txBody></p:sp>"#
        ));
        sp_tree_mut(root).unwrap().children.extend(next);
    }
    let ring = format!(
        r#"<p:sndAc><p:stSnd><p:snd r:embed="{sound}" name="sound1.wav"/></p:stSnd></p:sndAc>"#
    );
    root.children.extend(nodes(&format!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" Requires="p14"><p:transition spd="slow" p14:dur="2000"><p14:reveal/>{ring}</p:transition></mc:Choice><mc:Fallback><p:transition spd="slow"><p:fade/>{ring}</p:transition></mc:Fallback></mc:AlternateContent>"#
    )));
    let third =
        format!(r#"<p:spTgt spid="{body}"><p:txEl><p:pRg st="2" end="2"/></p:txEl></p:spTgt>"#);
    let plays = format!(
        r#"<p:video><p:cMediaNode vol="80000"><p:cTn id="11" fill="hold" display="0"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst></p:cTn><p:tgtEl>{}</p:tgtEl></p:cMediaNode></p:video>"#,
        shape(film)
    );
    let clicks = [appears(3, &third), appears(7, &shape(picture))];
    let tree = timing(&clicks, &plays, (body, r#" build="p""#));
    root.children.extend(nodes(&tree));
    deck.touch(one);

    let root = &mut deck.doc(two).unwrap().root;
    let empty = id_of(root, "placeholder");
    let group = next_id(root);
    let member = group + 1;
    let tree = sp_tree_mut(root).unwrap();
    let holder = tree.els_mut().find(|e| shape_id(e) == Some(empty)).unwrap();
    holder.walk_mut(&mut |e| {
        if e.local() == "p" {
            e.children.clear();
        }
    });
    tree.children.extend(nodes(&format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{group}" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="900000"/><a:chOff x="0" y="0"/><a:chExt cx="900000" cy="900000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="{member}" name="Member"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="900000"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom></p:spPr></p:sp></p:grpSp>"#
    )));
    let clicks = [appears(3, &shape(empty)), appears(7, &shape(member))];
    let tree = timing(&clicks, "", (empty, ""));
    let plain = r#"<p:transition spd="slow"><p:push dir="u"/></p:transition>"#;
    root.children.extend(nodes(&format!("{plain}{tree}")));
    deck.touch(two);

    MotionDeck {
        bytes: deck.save().unwrap(),
        slides,
        body,
        picture,
        film,
        button,
        table,
        chart,
        empty,
        group,
        member,
    }
}
