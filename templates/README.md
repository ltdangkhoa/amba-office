# Bundled Office templates

| Path | Licence | Used for |
|------|---------|----------|
| `neutral-deck/` | Authored for this crate; MIT OR Apache-2.0 like the code; no third-party content | Default PowerPoint template for new decks (`pptx::neutral`) |
| `neutral-doc/` | Authored for this crate; MIT OR Apache-2.0 like the code; no third-party content | Default Word template for new documents (`docx::neutral`) |

`neutral-deck/` holds the XML parts of a `.potx` package: one 16:9 master, theme "AMBA
Neutral" (slate text, blue accent; Arial for Latin and Vietnamese, Yu Gothic / Malgun Gothic /
Microsoft YaHei for Japanese / Korean / Chinese through the theme's script fonts), a notes
master and seven layouts: Title Slide, Title and Content, Two Content, Section Header, Title
Only, Blank, Title and Key Figures (four KPI cards above a content area). The crate embeds the
parts at build time (`src/pptx/neutral.rs`) and zips them in memory; nothing is downloaded.

`gen_neutral_deck.py` is the dev-only generator of these parts (never run by the crate). Edit it and re-run it rather than editing layouts by hand.

`neutral-doc/` holds the XML parts of a `.dotx` package: A4 portrait with 2.5 cm margins, a
footer with the page number, theme "AMBA Neutral" (the deck's colours and fonts, with Yu
Gothic / Malgun Gothic / Microsoft YaHei / Microsoft JhengHei script fonts), numbering for
bullets and numbered lists (nine levels each) and the styles Title, Subtitle, Heading 1–3,
Normal, List Bullet, List Number, Caption, Quote, Code, Table Grid, Hyperlink, Header, Footer,
TOC Heading and TOC 1–3. Embedded by `src/docx/neutral.rs`;
`gen_neutral_doc.py` is its dev-only generator.
