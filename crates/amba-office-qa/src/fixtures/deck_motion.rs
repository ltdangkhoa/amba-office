//! `deck-motion-pptx`: slides that move. Slide 1 has a transition, the third line of its body
//! comes in on a click, and so do a text box and a block; it has a film with the usual link that
//! plays it, and a button to the next slide. Slide 2 has another transition and a circle that
//! comes in. Slide 3 stands still. The scenario `p-motion` relies on the names and the texts.

use std::path::Path;

use super::deck_edit::{body, package, pt, shape, textbox, title, write_parts, Deck, Slide};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MEDIA_REL: &str = "http://schemas.microsoft.com/office/2007/relationships/media";

const BODY: u32 = 3;
const BOX: u32 = 4;
const BLOCK: u32 = 5;
const FILM: u32 = 6;
const BUTTON: u32 = 7;
/// On slide 2.
const CIRCLE: u32 = 4;

/// The film with its poster. The link leads nowhere: its relationship id is empty.
fn film() -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{FILM}" name="Phim"><a:hlinkClick r:id="" action="ppaction://media"/></p:cNvPr><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr><a:videoFile r:link="rId4"/><p:extLst><p:ext uri="{{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}}"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:embed="rId5"/></p:ext></p:extLst></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="6400000" y="4300000"/><a:ext cx="2400000" cy="1200000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    )
}

/// The button to the next slide, with a link that leads nowhere either.
fn button() -> String {
    let paras = pt("Tiếp");
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{BUTTON}" name="Nút tiếp"><a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=nextslide"/></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="9400000" y="5000000"/><a:ext cx="1400000" cy="500000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/>{paras}</p:txBody></p:sp>"#
    )
}

/// A click that fades `target` in; its five time nodes count from `n`.
fn fades_in(n: u32, target: &str) -> String {
    let (inner, effect, set, fade) = (n + 1, n + 2, n + 3, n + 4);
    let now = r#"<p:stCondLst><p:cond delay="0"/></p:stCondLst>"#;
    format!(
        r#"<p:par><p:cTn id="{n}" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{inner}" fill="hold">{now}<p:childTnLst><p:par><p:cTn id="{effect}" presetID="10" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="clickEffect">{now}<p:childTnLst><p:set><p:cBhvr><p:cTn id="{set}" dur="1" fill="hold">{now}</p:cTn><p:tgtEl>{target}</p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set><p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn id="{fade}" dur="500"/><p:tgtEl>{target}</p:tgtEl></p:cBhvr></p:animEffect></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#
    )
}

fn whole(id: u32) -> String {
    format!(r#"<p:spTgt spid="{id}"/>"#)
}

/// The timing tree: the clicks, what stands beside the main sequence, and how texts are built.
fn timing(clicks: &str, beside: &str, built: &str) -> String {
    let turns = |evt: &str| {
        format!(r#"<p:cond evt="{evt}" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>"#)
    };
    let (back, on) = (turns("onPrev"), turns("onNext"));
    format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{clicks}</p:childTnLst></p:cTn><p:prevCondLst>{back}</p:prevCondLst><p:nextCondLst>{on}</p:nextCondLst></p:seq>{beside}</p:childTnLst></p:cTn></p:par></p:tnLst><p:bldLst>{built}</p:bldLst></p:timing>"#
    )
}

/// The transition and the animations of slide 1.
fn first_moves() -> String {
    let third =
        format!(r#"<p:spTgt spid="{BODY}"><p:txEl><p:pRg st="2" end="2"/></p:txEl></p:spTgt>"#);
    let clicks = [
        fades_in(3, &third),
        fades_in(8, &whole(BOX)),
        fades_in(13, &whole(BLOCK)),
    ];
    // The film's own node, and the click on it that plays it or holds it.
    let film = whole(FILM);
    let plays = format!(
        r#"<p:video><p:cMediaNode vol="80000"><p:cTn id="18" fill="hold" display="0"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst></p:cTn><p:tgtEl>{film}</p:tgtEl></p:cMediaNode></p:video><p:seq concurrent="1" nextAc="seek"><p:cTn id="19" restart="whenNotActive" fill="hold" evtFilter="cancelBubble" nodeType="interactiveSeq"><p:stCondLst><p:cond evt="onClick" delay="0"><p:tgtEl>{film}</p:tgtEl></p:cond></p:stCondLst><p:endSync evt="end" delay="0"><p:rtn val="all"/></p:endSync><p:childTnLst><p:par><p:cTn id="20" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="21" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="22" presetID="2" presetClass="mediacall" presetSubtype="0" fill="hold" nodeType="clickEffect"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:cmd type="call" cmd="togglePause"><p:cBhvr><p:cTn id="23" dur="1" fill="hold"/><p:tgtEl>{film}</p:tgtEl></p:cBhvr></p:cmd></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn><p:nextCondLst><p:cond evt="onClick" delay="0"><p:tgtEl>{film}</p:tgtEl></p:cond></p:nextCondLst></p:seq>"#
    );
    let built = format!(
        r#"<p:bldP spid="{BODY}" grpId="0" build="p"/><p:bldP spid="{BOX}" grpId="0"/><p:bldP spid="{BLOCK}" grpId="0" animBg="1"/>"#
    );
    let turns = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" Requires="p14"><p:transition spd="slow" p14:dur="2000"><p14:reveal/></p:transition></mc:Choice><mc:Fallback><p:transition spd="slow"><p:fade/></p:transition></mc:Fallback></mc:AlternateContent>"#;
    turns.to_string() + &timing(&clicks.concat(), &plays, &built)
}

fn second_moves() -> String {
    let built = format!(r#"<p:bldP spid="{CIRCLE}" grpId="0" animBg="1"/>"#);
    let turns = r#"<p:transition spd="slow"><p:push dir="u"/></p:transition>"#;
    turns.to_string() + &timing(&fades_in(3, &whole(CIRCLE)), "", &built)
}

fn parts() -> Result<Vec<(String, Vec<u8>)>, String> {
    let square = r#"<a:bodyPr wrap="square"/>"#;
    let lines = pt("Một") + &pt("Hai") + &pt("Ba");
    let deck = Deck {
        name: "deck-motion",
        styled: false,
        slides: vec![
            Slide::new(2)
                .add(title(2, "Chuyển động"))
                .add(body(BODY, &lines))
                .add(textbox(
                    BOX,
                    "Hộp hiện dần",
                    "",
                    (6_400_000, 1_900_000, 4_000_000, 600_000),
                    square,
                    &pt("Hộp hiện dần"),
                ))
                .add(shape(
                    BLOCK,
                    "Khối hiện dần",
                    (6_400_000, 2_800_000, 3_000_000, 1_000_000),
                    "2E75B6",
                    &pt("Khối"),
                ))
                .add(film())
                .add(button()),
            Slide::new(5).add(title(2, "Trang hai")).add(shape(
                CIRCLE,
                "Hình hiện dần",
                (838_200, 2_000_000, 3_000_000, 1_500_000),
                "70AD47",
                &pt("Hình"),
            )),
            Slide::new(5).add(title(2, "Đứng yên")),
        ],
    };
    let film_rels = format!(
        r#"<Relationship Id="rId3" Type="{REL}/image" Target="../media/image1.png"/><Relationship Id="rId4" Type="{REL}/video" Target="../media/media1.mp4"/><Relationship Id="rId5" Type="{MEDIA_REL}" Target="../media/media1.mp4"/>"#
    );
    let mut parts = package(&deck);
    for (name, bytes) in &mut parts {
        // What is put before the end of the part's root.
        let (end, more) = match name.as_str() {
            "ppt/slides/slide1.xml" => ("</p:sld>", first_moves()),
            "ppt/slides/slide2.xml" => ("</p:sld>", second_moves()),
            "ppt/slides/_rels/slide1.xml.rels" => ("</Relationships>", film_rels.clone()),
            "[Content_Types].xml" => (
                r#"<Default Extension="xml""#,
                r#"<Default Extension="png" ContentType="image/png"/><Default Extension="mp4" ContentType="video/mp4"/>"#
                    .to_string(),
            ),
            _ => continue,
        };
        let xml = String::from_utf8_lossy(bytes).into_owned();
        if xml.matches(end).count() != 1 {
            return Err(format!("{name}: no single {end}"));
        }
        *bytes = xml.replace(end, &(more + end)).into_bytes();
    }
    let poster = super::pictures::solid_png([90, 60, 140])?;
    parts.push(("ppt/media/image1.png".into(), poster));
    let film = b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom".to_vec();
    parts.push(("ppt/media/media1.mp4".into(), film));
    Ok(parts)
}

/// Fixture `deck-motion-pptx`.
pub fn deck_motion_pptx(path: &Path) -> Result<(), String> {
    write_parts(&parts()?, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_animation_is_of_a_shape_on_its_slide() {
        let parts = parts().unwrap();
        for (slide, animated) in [(1, vec![BODY, BOX, BLOCK, FILM]), (2, vec![CIRCLE])] {
            let name = format!("ppt/slides/slide{slide}.xml");
            let bytes = &parts.iter().find(|p| p.0 == name).unwrap().1;
            let xml = String::from_utf8(bytes.clone()).unwrap();
            let named = xml.split(r#"spid=""#).skip(1);
            let mut ids: Vec<u32> = named
                .map(|s| s.split('"').next().unwrap().parse().unwrap())
                .collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids, animated, "{name}");
            for id in ids {
                assert!(xml.contains(&format!(r#"<p:cNvPr id="{id}""#)), "{id}");
            }
            let tree = xml.split("</p:cSld>").next().unwrap();
            assert!(!tree.contains("<p:timing>"), "{name}");
        }
    }
}
