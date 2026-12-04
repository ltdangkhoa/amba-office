# Dev-only generator of the bundled neutral Word template parts (TASK-461). Run from the repo root:
#   python3 templates/gen_neutral_doc.py templates/neutral-doc  (from the crate directory)
# The XML parts it writes are the source of truth the app embeds (src/docx/neutral.rs);
# never shipped or run by the app.
import os, sys
OUT = sys.argv[1]
HDR = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main'
R = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
WP = 'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'
CT = 'application/vnd.openxmlformats-officedocument'

def w(path, s):
    p = os.path.join(OUT, path)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, 'w', encoding='utf-8').write(HDR + s + '\n')

def rels(items):
    return '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + ''.join(
        f'<Relationship Id="{i}" Type="{t}" Target="{g}"/>' for i, t, g in items) + '</Relationships>'

# Package
def ov(part, ct):
    return f'<Override PartName="/{part}" ContentType="{ct}"/>'
w('[Content_Types].xml',
  '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
  '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
  '<Default Extension="xml" ContentType="application/xml"/>'
  + ov('word/document.xml', f'{CT}.wordprocessingml.template.main+xml')
  + ov('word/styles.xml', f'{CT}.wordprocessingml.styles+xml')
  + ov('word/numbering.xml', f'{CT}.wordprocessingml.numbering+xml')
  + ov('word/settings.xml', f'{CT}.wordprocessingml.settings+xml')
  + ov('word/fontTable.xml', f'{CT}.wordprocessingml.fontTable+xml')
  + ov('word/footer1.xml', f'{CT}.wordprocessingml.footer+xml')
  + ov('word/theme/theme1.xml', f'{CT}.theme+xml')
  + ov('docProps/core.xml', 'application/vnd.openxmlformats-package.core-properties+xml')
  + ov('docProps/app.xml', f'{CT}.extended-properties+xml')
  + '</Types>')
w('_rels/.rels', rels([
    ('rId1', f'{R}/officeDocument', 'word/document.xml'),
    ('rId2', 'http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties', 'docProps/core.xml'),
    ('rId3', f'{R}/extended-properties', 'docProps/app.xml')]))
w('docProps/core.xml',
  '<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" '
  'xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" '
  'xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title></dc:title><dc:creator>AMBA</dc:creator>'
  '<cp:lastModifiedBy>AMBA</cp:lastModifiedBy></cp:coreProperties>')
w('docProps/app.xml',
  '<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties">'
  '<Template>AMBA Neutral</Template><Application>AMBA</Application><DocSecurity>0</DocSecurity></Properties>')
w('word/_rels/document.xml.rels', rels([
    ('rId1', f'{R}/styles', 'styles.xml'),
    ('rId2', f'{R}/numbering', 'numbering.xml'),
    ('rId3', f'{R}/settings', 'settings.xml'),
    ('rId4', f'{R}/fontTable', 'fontTable.xml'),
    ('rId5', f'{R}/theme', 'theme/theme1.xml'),
    ('rId6', f'{R}/footer', 'footer1.xml')]))

# Document: A4 portrait, 2.5 cm margins, footer with the page number. One empty paragraph (a
# template body; new documents replace it).
w('word/document.xml',
  f'<w:document xmlns:w="{W}" xmlns:r="{R}" xmlns:wp="{WP}"><w:body><w:p/>'
  '<w:sectPr><w:footerReference w:type="default" r:id="rId6"/><w:pgSz w:w="11906" w:h="16838"/>'
  '<w:pgMar w:top="1418" w:right="1418" w:bottom="1418" w:left="1418" w:header="709" w:footer="709" w:gutter="0"/>'
  '<w:cols w:space="708"/><w:docGrid w:linePitch="360"/></w:sectPr></w:body></w:document>')
w('word/footer1.xml',
  f'<w:ftr xmlns:w="{W}" xmlns:r="{R}"><w:p><w:pPr><w:pStyle w:val="Footer"/><w:jc w:val="center"/></w:pPr>'
  '<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r>'
  '<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>'
  '</w:p></w:ftr>')

# Styles
def rpr(sz=None, b=False, i=False, color=None, fonts=None, major=False):
    s = ''
    if fonts:
        s += f'<w:rFonts w:ascii="{fonts}" w:hAnsi="{fonts}" w:cs="{fonts}"/>'
    elif major:
        s += '<w:rFonts w:asciiTheme="majorHAnsi" w:eastAsiaTheme="majorEastAsia" w:hAnsiTheme="majorHAnsi" w:cstheme="majorBidi"/>'
    if b:
        s += '<w:b/><w:bCs/>'
    if i:
        s += '<w:i/><w:iCs/>'
    if color:
        s += f'<w:color w:val="{color}"/>'
    if sz:
        s += f'<w:sz w:val="{sz}"/><w:szCs w:val="{sz}"/>'
    return f'<w:rPr>{s}</w:rPr>' if s else ''

def pstyle(sid, name, ppr='', r='', based='Normal', nxt='Normal', extra='', ui=None):
    b = f'<w:basedOn w:val="{based}"/>' if based else ''
    n = f'<w:next w:val="{nxt}"/>' if nxt else ''
    u = f'<w:uiPriority w:val="{ui}"/>' if ui is not None else ''
    p = f'<w:pPr>{ppr}</w:pPr>' if ppr else ''
    return f'<w:style w:type="paragraph" w:styleId="{sid}"><w:name w:val="{name}"/>{b}{n}{extra}{u}<w:qFormat/>{p}{r}</w:style>'

def heading(n, sz, color, before, after):
    return pstyle(f'Heading{n}', f'heading {n}',
                  f'<w:keepNext/><w:keepLines/><w:spacing w:before="{before}" w:after="{after}"/><w:outlineLvl w:val="{n - 1}"/>',
                  rpr(sz, b=True, color=color, major=True), ui=9)

BORDER = 'w:val="single" w:sz="4" w:space="0" w:color="CBD5E1"'
styles = (
    f'<w:styles xmlns:w="{W}">'
    '<w:docDefaults><w:rPrDefault><w:rPr>'
    '<w:rFonts w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorEastAsia" w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"/>'
    '<w:color w:val="1E293B"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US" w:eastAsia="en-US" w:bidi="ar-SA"/>'
    '</w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault>'
    '</w:docDefaults>'
    '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>'
    '<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/><w:unhideWhenUsed/></w:style>'
    '<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:uiPriority w:val="99"/><w:semiHidden/><w:unhideWhenUsed/>'
    '<w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/>'
    '<w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>'
    '<w:style w:type="numbering" w:default="1" w:styleId="NoList"><w:name w:val="No List"/><w:uiPriority w:val="99"/><w:semiHidden/><w:unhideWhenUsed/></w:style>'
    + pstyle('Title', 'Title', '<w:spacing w:before="0" w:after="120" w:line="240" w:lineRule="auto"/><w:contextualSpacing/>',
             rpr(52, b=True, color='0F172A', major=True), ui=10)
    + pstyle('Subtitle', 'Subtitle', '<w:spacing w:after="360"/>', rpr(28, color='475569'), ui=11)
    + heading(1, 32, '0F172A', 360, 120)
    + heading(2, 26, '1E3A8A', 280, 80)
    + heading(3, 23, '334155', 220, 60)
    + pstyle('ListBullet', 'List Bullet', '<w:numPr><w:numId w:val="1"/></w:numPr><w:spacing w:after="60"/><w:contextualSpacing/>', ui=36)
    + pstyle('ListNumber', 'List Number', '<w:numPr><w:numId w:val="2"/></w:numPr><w:spacing w:after="60"/><w:contextualSpacing/>', ui=37)
    + pstyle('Caption', 'caption', '<w:spacing w:before="60" w:after="240"/><w:jc w:val="center"/>', rpr(18, i=True, color='475569'), ui=35)
    + pstyle('Quote', 'Quote',
             '<w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="2563EB"/></w:pBdr><w:spacing w:before="120" w:after="160"/><w:ind w:left="567" w:right="567"/>',
             rpr(i=True, color='475569'), ui=29)
    + pstyle('Code', 'Code',
             '<w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/><w:ind w:left="113" w:right="113"/>',
             rpr(19, fonts='Consolas', color='0F172A'), ui=40)
    + pstyle('Header', 'header', '<w:tabs><w:tab w:val="center" w:pos="4535"/><w:tab w:val="right" w:pos="9070"/></w:tabs><w:spacing w:after="0" w:line="240" w:lineRule="auto"/>', ui=99)
    + pstyle('Footer', 'footer', '<w:tabs><w:tab w:val="center" w:pos="4535"/><w:tab w:val="right" w:pos="9070"/></w:tabs><w:spacing w:after="0" w:line="240" w:lineRule="auto"/>', rpr(18, color='64748B'), ui=99)
    + pstyle('TOCHeading', 'TOC Heading', '<w:outlineLvl w:val="9"/>', based='Heading1', ui=39)
    + pstyle('TOC1', 'toc 1', '<w:spacing w:after="100"/>', ui=39)
    + pstyle('TOC2', 'toc 2', '<w:spacing w:after="100"/><w:ind w:left="220"/>', ui=39)
    + pstyle('TOC3', 'toc 3', '<w:spacing w:after="100"/><w:ind w:left="440"/>', ui=39)
    + '<w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/><w:uiPriority w:val="99"/><w:unhideWhenUsed/>'
      '<w:rPr><w:color w:val="2563EB"/><w:u w:val="single"/></w:rPr></w:style>'
    + '<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/><w:uiPriority w:val="39"/>'
      '<w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr>'
      f'<w:tblPr><w:tblBorders><w:top {BORDER}/><w:left {BORDER}/><w:bottom {BORDER}/><w:right {BORDER}/><w:insideH {BORDER}/><w:insideV {BORDER}/></w:tblBorders>'
      '<w:tblCellMar><w:top w:w="57" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="57" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr>'
      '<w:tblStylePr w:type="firstRow"><w:rPr><w:b/><w:bCs/></w:rPr><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/></w:tcPr></w:tblStylePr>'
      '</w:style>'
    + '</w:styles>')
w('word/styles.xml', styles)

# Numbering: 1 = bullets, 2 = decimal / letter / roman, nine levels each.
def lvl(i, fmt, text, font=None):
    left = 360 * (i + 1) + 360
    rp = f'<w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}" w:hint="default"/></w:rPr>' if font else ''
    return (f'<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/>'
            f'<w:pPr><w:ind w:left="{left}" w:hanging="360"/></w:pPr>{rp}</w:lvl>')
BULLETS = ['•', '◦', '▪']
bullet = ''.join(lvl(i, 'bullet', BULLETS[i % 3], 'Arial') for i in range(9))
FMTS = ['decimal', 'lowerLetter', 'lowerRoman']
number = ''.join(lvl(i, FMTS[i % 3], f'%{i + 1}.') for i in range(9))
w('word/numbering.xml',
  f'<w:numbering xmlns:w="{W}">'
  f'<w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>{bullet}</w:abstractNum>'
  f'<w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>{number}</w:abstractNum>'
  '<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>'
  '</w:numbering>')

w('word/settings.xml',
  f'<w:settings xmlns:w="{W}"><w:zoom w:percent="100"/><w:defaultTabStop w:val="720"/>'
  '<w:characterSpacingControl w:val="doNotCompress"/><w:compat><w:compatSetting w:name="compatibilityMode" '
  'w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat>'
  '<w:themeFontLang w:val="en-US"/><w:decimalSymbol w:val="."/><w:listSeparator w:val=","/></w:settings>')

def font(name, panose=None, charset='00', family='swiss'):
    p = f'<w:panose1 w:val="{panose}"/>' if panose else ''
    return f'<w:font w:name="{name}">{p}<w:charset w:val="{charset}"/><w:family w:val="{family}"/><w:pitch w:val="variable"/></w:font>'
w('word/fontTable.xml',
  f'<w:fonts xmlns:w="{W}">' + font('Arial', '020B0604020202020204') + font('Consolas', '020B0609020204030204', '00', 'modern')
  + font('Yu Gothic', None, '80') + font('Malgun Gothic', None, '81') + font('Microsoft YaHei', None, '86')
  + font('Microsoft JhengHei', None, '88') + '</w:fonts>')

# Theme: the deck template's colours and fonts (Arial; Japanese / Korean / Chinese script fonts).
def theme(name):
    scripts = [('Jpan', 'Yu Gothic'), ('Hang', 'Malgun Gothic'), ('Hans', 'Microsoft YaHei'), ('Hant', 'Microsoft JhengHei'), ('Thai', 'Tahoma'), ('Arab', 'Arial'), ('Hebr', 'Arial')]
    fonts = ''.join(f'<a:font script="{s}" typeface="{t}"/>' for s, t in scripts)
    face = '<a:latin typeface="Arial" panose="020B0604020202020204"/><a:ea typeface=""/><a:cs typeface=""/>'
    colors = [('dk1', '0F172A'), ('lt1', 'FFFFFF'), ('dk2', '475569'), ('lt2', 'F8FAFC'), ('accent1', '2563EB'), ('accent2', '10B981'),
              ('accent3', 'F59E0B'), ('accent4', '8B5CF6'), ('accent5', 'EC4899'), ('accent6', '06B6D4'), ('hlink', '2563EB'), ('folHlink', '1D4ED8')]
    clr = ''.join(f'<a:{k}><a:srgbClr val="{v}"/></a:{k}>' for k, v in colors)
    fill = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'
    ln = lambda wd: f'<a:ln w="{wd}" cap="flat" cmpd="sng" algn="ctr">{fill}<a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>'
    eff = '<a:effectStyle><a:effectLst/></a:effectStyle>'
    return (f'<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="{name}"><a:themeElements>'
            f'<a:clrScheme name="{name}">{clr}</a:clrScheme>'
            f'<a:fontScheme name="{name}"><a:majorFont>{face}{fonts}</a:majorFont><a:minorFont>{face}{fonts}</a:minorFont></a:fontScheme>'
            f'<a:fmtScheme name="{name}"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst>'
            f'<a:lnStyleLst>{ln(6350)}{ln(12700)}{ln(19050)}</a:lnStyleLst><a:effectStyleLst>{eff}{eff}{eff}</a:effectStyleLst>'
            f'<a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>')
w('word/theme/theme1.xml', theme('AMBA Neutral'))
