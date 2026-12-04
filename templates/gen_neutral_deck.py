# Dev-only generator of the bundled neutral deck template parts (TASK-461). Run from the repo root:
#   python3 templates/gen_neutral_deck.py templates/neutral-deck  (from the crate directory)
# The XML parts it writes are the source of truth the app embeds (src/pptx/neutral.rs);
# never shipped or run by the app.
import os, sys
OUT = sys.argv[1]
NS = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"'
HDR = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
CT = 'application/vnd.openxmlformats-officedocument.presentationml'

def w(path, s):
    p = os.path.join(OUT, path)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, 'w', encoding='utf-8').write(HDR + s + '\n')

def rels(items):
    return '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + ''.join(
        f'<Relationship Id="{i}" Type="{REL}/{t}" Target="{g}"/>' for i, t, g in items) + '</Relationships>'

def xfrm(x, y, cx, cy):
    return f'<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'

def ph(id_, name, phattrs, geom=None, body='<a:bodyPr/>', lst='<a:lstStyle/>', text='', sppr_extra=''):
    sp = f'<p:spPr>{xfrm(*geom) if geom else ""}{sppr_extra}</p:spPr>'
    paras = text or '<a:p><a:endParaRPr lang="en-US"/></a:p>'
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{id_}" name="{name}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr>'
            f'<p:nvPr><p:ph {phattrs}/></p:nvPr></p:nvSpPr>{sp}<p:txBody>{body}{lst}{paras}</p:txBody></p:sp>')

def para(t, lvl=None):
    p = f'<a:pPr lvl="{lvl}"/>' if lvl else ''
    return f'<a:p>{p}<a:r><a:rPr lang="en-US"/><a:t>{t}</a:t></a:r></a:p>'

TREE_HEAD = ('<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
             '<p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>')

# Geometry (16:9, EMU)
W, H = 12192000, 6858000
L, CW = 838200, 10515600
TITLE = (L, 365125, CW, 1325563)
BODY = (L, 1825625, CW, 4351338)
DT = (L, 6356350, 2743200, 365125)
FTR = (4038600, 6356350, 4114800, 365125)
NUM = (8610600, 6356350, 2743200, 365125)

def footers(start):
    return (ph(start, 'Date Placeholder', 'type="dt" sz="half" idx="10"', DT)
            + ph(start + 1, 'Footer Placeholder', 'type="ftr" sz="quarter" idx="11"', FTR)
            + ph(start + 2, 'Slide Number Placeholder', 'type="sldNum" sz="quarter" idx="12"', NUM,
                 text='<a:p><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-US"/><a:t>‹#›</a:t></a:fld><a:endParaRPr lang="en-US"/></a:p>'))

def color(s):
    return f'<a:solidFill><a:schemeClr val="{s}"/></a:solidFill>'

FONT = '<a:latin typeface="+mj-lt"/><a:ea typeface="+mj-ea"/><a:cs typeface="+mj-cs"/>'
MFONT = '<a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/>'

def lvl(n, marl, ind, sz, bu, extra=''):
    b = f'<a:buFont typeface="Arial" panose="020B0604020202020204" pitchFamily="34" charset="0"/><a:buChar char="{bu}"/>' if bu else '<a:buNone/>'
    return (f'<a:lvl{n}pPr marL="{marl}" indent="{ind}" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1">'
            f'<a:lnSpc><a:spcPct val="100000"/></a:lnSpc><a:spcBef><a:spcPts val="{600 if n == 1 else 300}"/></a:spcBef>{b}'
            f'<a:defRPr sz="{sz}" kern="1200">{color("tx1")}{MFONT}</a:defRPr></a:lvl{n}pPr>')

body_style = ''.join([
    lvl(1, 228600, -228600, 2000, '•'), lvl(2, 685800, -228600, 1800, '–'), lvl(3, 1143000, -228600, 1600, '•'),
    lvl(4, 1600200, -228600, 1400, '–'), lvl(5, 2057400, -228600, 1400, '•'), lvl(6, 2514600, -228600, 1400, '•'),
    lvl(7, 2971800, -228600, 1400, '•'), lvl(8, 3429000, -228600, 1400, '•'), lvl(9, 3886200, -228600, 1400, '•'),
])
other = ''.join(
    f'<a:lvl{n}pPr marL="{(n-1)*457200}" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:defRPr sz="1800" kern="1200">{color("tx1")}{MFONT}</a:defRPr></a:lvl{n}pPr>'
    for n in range(1, 10))

ACCENT_BAR = (f'<p:sp><p:nvSpPr><p:cNvPr id="7" name="Accent Bar"/><p:cNvSpPr/><p:nvPr userDrawn="1"/></p:nvSpPr>'
              f'<p:spPr>{xfrm(L, 1690688, 914400, 45720)}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{color("accent1")}<a:ln><a:noFill/></a:ln></p:spPr>'
              f'<p:txBody><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>')

master_tree = (TREE_HEAD
    + ph(2, 'Title Placeholder 1', 'type="title"', TITLE, '<a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0" anchor="b"><a:normAutofit/></a:bodyPr>', text=para('Click to edit Master title style'))
    + ph(3, 'Text Placeholder 2', 'type="body" idx="1"', BODY, '<a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0"><a:normAutofit/></a:bodyPr>',
         text=para('Click to edit Master text styles') + para('Second level', 1) + para('Third level', 2) + para('Fourth level', 3) + para('Fifth level', 4))
    + ph(4, 'Date Placeholder 3', 'type="dt" sz="half" idx="2"', DT, '<a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0" anchor="ctr"/>',
         f'<a:lstStyle><a:lvl1pPr algn="l"><a:defRPr sz="1200">{color("tx2")}</a:defRPr></a:lvl1pPr></a:lstStyle>')
    + ph(5, 'Footer Placeholder 4', 'type="ftr" sz="quarter" idx="3"', FTR, '<a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0" anchor="ctr"/>',
         f'<a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="1200">{color("tx2")}</a:defRPr></a:lvl1pPr></a:lstStyle>')
    + ph(6, 'Slide Number Placeholder 5', 'type="sldNum" sz="quarter" idx="4"', NUM, '<a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0" anchor="ctr"/>',
         f'<a:lstStyle><a:lvl1pPr algn="r"><a:defRPr sz="1200">{color("tx2")}</a:defRPr></a:lvl1pPr></a:lstStyle>',
         text='<a:p><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-US"/><a:t>‹#›</a:t></a:fld><a:endParaRPr lang="en-US"/></a:p>')
    + ACCENT_BAR)

LAYOUTS = []  # (file#, name, type, extra attrs, tree, showMasterSp)

def layout(name, typ, tree, show_master=True, extra=''):
    LAYOUTS.append((name, typ, tree, show_master, extra))

NOBU = '<a:buNone/>'
layout('Title Slide', 'title', TREE_HEAD
    + ph(2, 'Title 1', 'type="ctrTitle"', (1524000, 1122363, 9144000, 2387600), '<a:bodyPr anchor="b"><a:normAutofit/></a:bodyPr>',
         '<a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400" b="1"/></a:lvl1pPr></a:lstStyle>', para('Click to edit Master title style'))
    + ph(3, 'Subtitle 2', 'type="subTitle" idx="1"', (1524000, 3602038, 9144000, 1655762), '<a:bodyPr><a:normAutofit/></a:bodyPr>',
         f'<a:lstStyle><a:lvl1pPr marL="0" indent="0" algn="ctr">{NOBU}<a:defRPr sz="2400">{color("tx2")}</a:defRPr></a:lvl1pPr></a:lstStyle>', para('Click to edit Master subtitle style'))
    + footers(4), show_master=False)
layout('Title and Content', 'obj', TREE_HEAD
    + ph(2, 'Title 1', 'type="title"', text=para('Click to edit Master title style'))
    + ph(3, 'Content Placeholder 2', 'idx="1"', text=para('Click to edit Master text styles') + para('Second level', 1) + para('Third level', 2))
    + footers(4))
half = (CW - 457200) // 2
layout('Two Content', 'twoObj', TREE_HEAD
    + ph(2, 'Title 1', 'type="title"', text=para('Click to edit Master title style'))
    + ph(3, 'Content Placeholder 2', 'sz="half" idx="1"', (L, 1825625, half, 4351338), '<a:bodyPr><a:normAutofit/></a:bodyPr>', text=para('Click to edit Master text styles') + para('Second level', 1))
    + ph(4, 'Content Placeholder 3', 'sz="half" idx="2"', (L + half + 457200, 1825625, half, 4351338), '<a:bodyPr><a:normAutofit/></a:bodyPr>', text=para('Click to edit Master text styles') + para('Second level', 1))
    + footers(5))
layout('Section Header', 'secHead', TREE_HEAD
    + ph(2, 'Title 1', 'type="title"', (831850, 1709738, CW, 2852737), '<a:bodyPr anchor="b"><a:normAutofit/></a:bodyPr>',
         '<a:lstStyle><a:lvl1pPr><a:defRPr sz="4400" b="1"/></a:lvl1pPr></a:lstStyle>', para('Click to edit Master title style'))
    + ph(3, 'Text Placeholder 2', 'type="body" idx="1"', (831850, 4589463, CW, 1500187), '<a:bodyPr><a:normAutofit/></a:bodyPr>',
         f'<a:lstStyle><a:lvl1pPr marL="0" indent="0">{NOBU}<a:defRPr sz="2000">{color("tx2")}</a:defRPr></a:lvl1pPr></a:lstStyle>', para('Click to edit Master text styles'))
    + footers(4), show_master=False)
layout('Title Only', 'titleOnly', TREE_HEAD + ph(2, 'Title 1', 'type="title"', text=para('Click to edit Master title style')) + footers(3))
layout('Blank', 'blank', TREE_HEAD + footers(2), show_master=False)
gap = 228600
cw = (CW - 3 * gap) // 4
card_lst = (f'<a:lstStyle><a:lvl1pPr marL="0" indent="0" algn="l">{NOBU}<a:defRPr sz="1300" b="1">{color("tx2")}</a:defRPr></a:lvl1pPr>'
            f'<a:lvl2pPr marL="0" indent="0" algn="l">{NOBU}<a:defRPr sz="3600" b="1">{color("tx1")}</a:defRPr></a:lvl2pPr>'
            f'<a:lvl3pPr marL="0" indent="0" algn="l">{NOBU}<a:defRPr sz="1400" b="1">{color("tx2")}</a:defRPr></a:lvl3pPr></a:lstStyle>')
card_fill = ('<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 8000"/></a:avLst></a:prstGeom>'
             '<a:solidFill><a:schemeClr val="bg2"/></a:solidFill><a:ln w="12700"><a:solidFill><a:srgbClr val="CBD5E1"/></a:solidFill></a:ln>')
cards = ''.join(
    ph(3 + i, f'KPI Card {i + 1}', f'type="body" sz="quarter" idx="{13 + i}"', (L + i * (cw + gap), 1825625, cw, 1600200),
       '<a:bodyPr lIns="200000" tIns="180000" rIns="200000" bIns="180000" anchor="ctr"><a:normAutofit/></a:bodyPr>', card_lst,
       para('Label') + para('Value', 1) + para('Change', 2), card_fill)
    for i in range(4))
layout('Title and Key Figures', 'cust', TREE_HEAD
    + ph(2, 'Title 1', 'type="title"', text=para('Click to edit Master title style'))
    + cards
    + ph(7, 'Content Placeholder 7', 'idx="1"', (L, 3611563, CW, 2565400), '<a:bodyPr><a:normAutofit/></a:bodyPr>', text=para('Click to edit Master text styles'))
    + footers(8), extra=' userDrawn="1"')

CLRMAP = '<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>'
ids = ''.join(f'<p:sldLayoutId id="{2147483649 + i}" r:id="rId{i + 1}"/>' for i in range(len(LAYOUTS)))
w('ppt/slideMasters/slideMaster1.xml',
  f'<p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{master_tree}</p:spTree></p:cSld>{CLRMAP}'
  f'<p:sldLayoutIdLst>{ids}</p:sldLayoutIdLst>'
  f'<p:txStyles><p:titleStyle><a:lvl1pPr algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcBef><a:spcPct val="0"/></a:spcBef><a:buNone/>'
  f'<a:defRPr sz="3600" b="1" kern="1200">{color("tx1")}{FONT}</a:defRPr></a:lvl1pPr></p:titleStyle>'
  f'<p:bodyStyle>{body_style}</p:bodyStyle><p:otherStyle><a:defPPr><a:defRPr lang="en-US"/></a:defPPr>{other}</p:otherStyle></p:txStyles></p:sldMaster>')
w('ppt/slideMasters/_rels/slideMaster1.xml.rels', rels(
    [(f'rId{i + 1}', 'slideLayout', f'../slideLayouts/slideLayout{i + 1}.xml') for i in range(len(LAYOUTS))]
    + [(f'rId{len(LAYOUTS) + 1}', 'theme', '../theme/theme1.xml')]))
for i, (name, typ, tree, show, extra) in enumerate(LAYOUTS):
    sm = '' if show else ' showMasterSp="0"'
    w(f'ppt/slideLayouts/slideLayout{i + 1}.xml',
      f'<p:sldLayout {NS}{sm} type="{typ}" preserve="1"{extra}><p:cSld name="{name}"><p:spTree>{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>')
    w(f'ppt/slideLayouts/_rels/slideLayout{i + 1}.xml.rels', rels([('rId1', 'slideMaster', '../slideMasters/slideMaster1.xml')]))

def theme(name):
    scripts = [('Jpan', 'Yu Gothic'), ('Hang', 'Malgun Gothic'), ('Hans', 'Microsoft YaHei'), ('Hant', 'Microsoft JhengHei'), ('Thai', 'Tahoma'), ('Arab', 'Arial'), ('Hebr', 'Arial')]
    fonts = ''.join(f'<a:font script="{s}" typeface="{t}"/>' for s, t in scripts)
    fill = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'
    ln = lambda w_: f'<a:ln w="{w_}" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>'
    return (f'<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="{name}"><a:themeElements>'
        '<a:clrScheme name="AMBA Neutral"><a:dk1><a:srgbClr val="0F172A"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>'
        '<a:dk2><a:srgbClr val="475569"/></a:dk2><a:lt2><a:srgbClr val="F8FAFC"/></a:lt2><a:accent1><a:srgbClr val="2563EB"/></a:accent1>'
        '<a:accent2><a:srgbClr val="10B981"/></a:accent2><a:accent3><a:srgbClr val="F59E0B"/></a:accent3><a:accent4><a:srgbClr val="8B5CF6"/></a:accent4>'
        '<a:accent5><a:srgbClr val="EC4899"/></a:accent5><a:accent6><a:srgbClr val="06B6D4"/></a:accent6><a:hlink><a:srgbClr val="2563EB"/></a:hlink>'
        '<a:folHlink><a:srgbClr val="1D4ED8"/></a:folHlink></a:clrScheme>'
        f'<a:fontScheme name="AMBA Neutral"><a:majorFont><a:latin typeface="Arial" panose="020B0604020202020204"/><a:ea typeface=""/><a:cs typeface=""/>{fonts}</a:majorFont>'
        f'<a:minorFont><a:latin typeface="Arial" panose="020B0604020202020204"/><a:ea typeface=""/><a:cs typeface=""/>{fonts}</a:minorFont></a:fontScheme>'
        f'<a:fmtScheme name="AMBA Neutral"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst>'
        f'<a:lnStyleLst>{ln(6350)}{ln(12700)}{ln(19050)}</a:lnStyleLst>'
        '<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>'
        f'<a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>')
w('ppt/theme/theme1.xml', theme('AMBA Neutral'))
w('ppt/theme/theme2.xml', theme('AMBA Neutral Notes'))

notes_tree = (TREE_HEAD
    + f'<p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg" idx="2"/></p:nvPr></p:nvSpPr>'
      f'<p:spPr>{xfrm(685800, 1143000, 5486400, 3086100)}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="12700"><a:solidFill><a:prstClr val="black"/></a:solidFill></a:ln></p:spPr></p:sp>'
    + ph(3, 'Notes Placeholder 2', 'type="body" sz="quarter" idx="3"', (685800, 4400550, 5486400, 3600450), '<a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0"/>', text=para('Click to edit Master text styles')))
notes_lvls = ''.join(f'<a:lvl{n}pPr marL="{(n-1)*457200}" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:defRPr sz="1200" kern="1200">{color("tx1")}{MFONT}</a:defRPr></a:lvl{n}pPr>' for n in range(1, 10))
w('ppt/notesMasters/notesMaster1.xml',
  f'<p:notesMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{notes_tree}</p:spTree></p:cSld>{CLRMAP}<p:notesStyle>{notes_lvls}</p:notesStyle></p:notesMaster>')
w('ppt/notesMasters/_rels/notesMaster1.xml.rels', rels([('rId1', 'theme', '../theme/theme2.xml')]))

dts = ''.join(f'<a:lvl{n}pPr marL="{(n-1)*457200}" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:defRPr sz="1800" kern="1200">{color("tx1")}{MFONT}</a:defRPr></a:lvl{n}pPr>' for n in range(1, 10))
w('ppt/presentation.xml',
  f'<p:presentation {NS} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>'
  f'<p:notesMasterIdLst><p:notesMasterId r:id="rId2"/></p:notesMasterIdLst><p:sldSz cx="{W}" cy="{H}" type="screen16x9"/><p:notesSz cx="6858000" cy="9144000"/>'
  f'<p:defaultTextStyle><a:defPPr><a:defRPr lang="en-US"/></a:defPPr>{dts}</p:defaultTextStyle></p:presentation>')
w('ppt/_rels/presentation.xml.rels', rels([
    ('rId1', 'slideMaster', 'slideMasters/slideMaster1.xml'), ('rId2', 'notesMaster', 'notesMasters/notesMaster1.xml'),
    ('rId3', 'presProps', 'presProps.xml'), ('rId4', 'viewProps', 'viewProps.xml'), ('rId5', 'theme', 'theme/theme1.xml'),
    ('rId6', 'tableStyles', 'tableStyles.xml')]))
w('ppt/presProps.xml', f'<p:presentationPr {NS}/>')
w('ppt/viewProps.xml', f'<p:viewPr {NS}><p:normalViewPr><p:restoredLeft sz="15620"/><p:restoredTop sz="94660"/></p:normalViewPr><p:gridSpacing cx="76200" cy="76200"/></p:viewPr>')
w('ppt/tableStyles.xml', '<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"/>')
w('docProps/core.xml', '<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>AMBA neutral deck</dc:title><dc:creator>AMBA</dc:creator></cp:coreProperties>')
w('docProps/app.xml', '<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><Application>AMBA</Application><PresentationFormat>Widescreen</PresentationFormat></Properties>')
w('_rels/.rels', rels([('rId1', 'officeDocument', 'ppt/presentation.xml')]).replace(
    '</Relationships>',
    '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>'
    '<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>'))
ov = lambda p, t: f'<Override PartName="/{p}" ContentType="{t}"/>'
types = ('<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
    '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'
    + ov('ppt/presentation.xml', f'{CT}.template.main+xml')
    + ov('ppt/slideMasters/slideMaster1.xml', f'{CT}.slideMaster+xml')
    + ''.join(ov(f'ppt/slideLayouts/slideLayout{i + 1}.xml', f'{CT}.slideLayout+xml') for i in range(len(LAYOUTS)))
    + ov('ppt/notesMasters/notesMaster1.xml', f'{CT}.notesMaster+xml')
    + ov('ppt/theme/theme1.xml', 'application/vnd.openxmlformats-officedocument.theme+xml')
    + ov('ppt/theme/theme2.xml', 'application/vnd.openxmlformats-officedocument.theme+xml')
    + ov('ppt/presProps.xml', f'{CT}.presProps+xml') + ov('ppt/viewProps.xml', f'{CT}.viewProps+xml')
    + ov('ppt/tableStyles.xml', f'{CT}.tableStyles+xml')
    + ov('docProps/core.xml', 'application/vnd.openxmlformats-package.core-properties+xml')
    + ov('docProps/app.xml', 'application/vnd.openxmlformats-officedocument.extended-properties+xml')
    + '</Types>')
w('[Content_Types].xml', types)
print('layouts', len(LAYOUTS))
