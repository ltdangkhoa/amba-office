# Bundled fonts

## Always compiled in

Two faces are part of every build (`amba_office::fonts::NOTO_SANS_TTF`, `FIRA_MONO_TTF`):
Noto Sans is the face `layout` measures text with and the fallback for any family the
machine lacks; Fira Mono is the monospaced face.

| File | Family | Licence | Covers |
|------|--------|---------|--------|
| `NotoSans-Regular.ttf` | Noto Sans (variable; Regular is its default instance, bold is instanced at `wght=700` in process) | SIL OFL 1.1 (`NotoSans-OFL.txt`) | Latin incl. Vietnamese, Greek, Cyrillic |
| `FiraMono-Medium.ttf` | Fira Mono Medium | SIL OFL 1.1 (`FiraMono-OFL.txt`) | Latin, Greek, Cyrillic |

Noto Sans: the variable cut from Google Fonts, "Copyright 2022 The Noto Project Authors
(https://github.com/notofonts/latin-greek-cyrillic)". Fira Mono: "Digitized data copyright
(c) 2012-2015, The Mozilla Foundation and Telefonica S.A.". Both unmodified, with their
licence texts unchanged. Neither is a CJK font.

SHA-256:

```
bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d  NotoSans-Regular.ttf
5f9173ce3d05fadef74c7eed06570d54e4f75bd0cd9860726fb2987a7f848292  FiraMono-Medium.ttf
```

## Metric-compatible fonts (feature `bundled-fonts`)

Compiled into the crate with the default feature `bundled-fonts` (`amba_office::fonts`,
loaded by `text::FontLibrary::bundled`). Turn the feature off (`default-features = false`) to
ship without them; the Office families below then fall back to Noto Sans.

| Files | Family | Stands in for | Licence | Reserved Font Name |
|-------|--------|---------------|---------|--------------------|
| `Carlito-Regular.ttf`, `Carlito-Bold.ttf`, `Carlito-Italic.ttf`, `Carlito-BoldItalic.ttf` | Carlito | Calibri | SIL OFL 1.1 (`Carlito-OFL.txt`) | "Carlito" |
| `caladea-regular.ttf`, `caladea-bold.ttf`, `caladea-italic.ttf`, `caladea-bolditalic.ttf` | Caladea | Cambria | SIL OFL 1.1 (`Caladea-OFL.txt`); the files' own `name` table says Apache 2.0 (`Caladea-Apache-2.0.txt`) | none |
| `LiberationSans-Regular.ttf`, `-Bold`, `-Italic`, `-BoldItalic` | Liberation Sans | Arial, Helvetica | SIL OFL 1.1 (`Liberation-OFL.txt`) | "Liberation" (Red Hat); "Arimo" (Google) |
| `LiberationSerif-Regular.ttf`, `-Bold`, `-Italic`, `-BoldItalic` | Liberation Serif | Times New Roman, Times | SIL OFL 1.1 (`Liberation-OFL.txt`) | "Liberation" (Red Hat); "Tinos" (Google) |
| `LiberationMono-Regular.ttf`, `-Bold`, `-Italic`, `-BoldItalic` | Liberation Mono | Courier New, Courier | SIL OFL 1.1 (`Liberation-OFL.txt`) | "Liberation" (Red Hat); "Cousine" (Google) |

"Metric-compatible" means the same advance width for every character, so text breaks into
lines where Office breaks it. Checked once against the Office fonts (TASK-770): Carlito has
Calibri's advance for 2,109 of the 2,111 code points both map ("ƒ" and "ɪ" differ) and the
same OS/2 win ascent and descent (1950 + 550 per 2048 em); Caladea's advances equal
Cambria's within the rounding of its 1000-unit em for text (a pangram with digits differs by
under 0.03 %; some symbols such as "⌡" or "℅" differ).

Liberation was checked the same way against the Arial, Times New Roman and Courier New that
macOS ships (TASK-772, read-only, nothing copied): all twelve faces have the Office font's
OS/2 win ascent and descent (Sans 1854 + 434, Serif 1825 + 443, Mono 1705 + 615 per 2048
em). Of the Latin, Greek, Cyrillic and punctuation code points both map, Liberation Sans
Regular differs from Arial in 4 of 1,546 ("ɪ", "Ѹ", "ѹ", "₪"), Liberation Serif Regular from
Times New Roman in 14 of 1,547 (the same Cyrillic pair and "₪", plus invisible bidi controls
that are zero-width in Liberation), and Liberation Mono from Courier New only in
zero-width combining and control characters; the other differences are Hebrew and Arabic,
which Liberation does not aim to match. Every Vietnamese letter has the Office font's width.

## Source

### Carlito and Caladea (TASK-770)

Copied unmodified from the copies ONLYOFFICE Desktop Editors ships
(`ONLYOFFICE.app/Contents/Resources/login/fonts/crosextra/` and `.../caladea/`), with the
licence files that sit next to them. Nothing was downloaded. Carlito: "Copyright (c)
2010-2013 by tyPoland Lukasz Dziedzic with Reserved Font Name "Carlito"". Caladea: "Copyright
(c) 2012 Huerta Tipografia" in the font, "Copyright 2012 The Caladea Project Authors" in the
licence file.

SHA-256:

```
b4ff23ba370cc95a3c349336b73f9c28514a1371210f89832efc85c4b1ea7131  Carlito-Regular.ttf
0f62ab34ad5d079a0a28fac01bcf7c7a724a4db4d6cb99cab9cabff382fbb80f  Carlito-Bold.ttf
718a0663864d37a4868220a19b9668a5fe10a46197f6df367b4c2c30c04c026c  Carlito-Italic.ttf
380764b6898d7b73ceae6384b2958b196d2a0428962ef3adf138d27947228666  Carlito-BoldItalic.ttf
d2f6cad33f191e65b68bd74e6d4f7708080a41b32db635866109df3090265d91  caladea-regular.ttf
74eda4fc5ffba0d8dc4aa76d41499f5ab76168d9ed6141c6417064c6244db9b6  caladea-bold.ttf
9c968bf60ba1e851cdfea77c71e3540c57792f77482dd241acc29d1425569c4e  caladea-italic.ttf
f47a35ad6cd0efa9914d93f9d03c93e30c55da43674bccfabac73b3c0d522c01  caladea-bolditalic.ttf
```

### Liberation (TASK-772)

From the official release 2.1.5 of <https://github.com/liberationfonts/liberation-fonts>,
file `liberation-fonts-ttf-2.1.5.tar.gz` (SHA-256
`7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0`), downloaded with the
maintainer's approval. The twelve TTFs are copied unmodified; `Liberation-OFL.txt` is the
release's `LICENSE` file, unchanged (SHA-256
`93fed46019c38bbe566b479d22148e2e8a1e85ada614accb0211c37b2c61c19b`). "Digitized data copyright
(c) 2010 Google Corporation with Reserved Font Arimo, Tinos and Cousine. Copyright (c) 2012
Red Hat, Inc. with Reserved Font Name Liberation." Original design by Steve Matteson
(Ascender).

SHA-256:

```
76d04c18ea243f426b7de1f3ad208e927008f961dc5945e5aad352d0dfde8ee8  LiberationSans-Regular.ttf
788abee4c806d660e8aee46689dd8540cd4bb98da03dcc9d171ce3efd99a9173  LiberationSans-Bold.ttf
e5bae5c4cde31f22142753855f4f8fb86da6ff39955ed3c0a11248b0d16948b0  LiberationSans-Italic.ttf
698da70fc191cc5f33ad4d6d3fe830fe4624b898ea2e3169955928b7c491f1ee  LiberationSans-BoldItalic.ttf
058ea80864aef09a23f45cbec2bb5400bc3dfbdea01c3f10538a21fcb497fb74  LiberationSerif-Regular.ttf
d754ba427cfe0bca54ae052384baa8f842da5bd6550ad4da024ac441e7a7d5ce  LiberationSerif-Bold.ttf
0e3dea9f8d613e006ccfa62201f33e265d19167bd0907725c3e145368b04fc2e  LiberationSerif-Italic.ttf
f17db8af71e24d2066b587546021d4f0b296be389512b658dec3c09affeb11a7  LiberationSerif-BoldItalic.ttf
f2b83c763e8afd21709333370bed4774337fae82267937e2b5aea7e2fbd922c1  LiberationMono-Regular.ttf
bd62a0672d0b9b6710b01df434c80ad54fa5f0835207eb7b17b7a761463067bb  LiberationMono-Bold.ttf
605c01c711b44480a7508d349dfbf3264e81fa43d69e61cfa7d10b86e764c4d1  LiberationMono-Italic.ttf
79451f3c09fe25116098853b7a2ca6e2436220ccc11af022979adbcf195be130  LiberationMono-BoldItalic.ttf
```

## Licence notes

- The SIL Open Font License 1.1 allows bundling, embedding and redistributing the fonts with
  software, as long as they are not sold on their own and the licence text travels with
  them. The fonts stay under the OFL; the crate's code stays MIT OR Apache-2.0.
- **Do not subset or otherwise modify Carlito under its name.** A subset is a Modified
  Version under the OFL, and a Modified Version may not use the Reserved Font Name
  "Carlito". The files are therefore shipped whole (about 2.8 MB for the four faces).
- **The same holds for Liberation**: a modified or subset Liberation may not be called
  "Liberation", nor use the names "Arimo", "Tinos" or "Cousine" reserved by Google for the
  digitized data it derives from. The twelve files are shipped whole (about 4.4 MB).
- Caladea has no Reserved Font Name. This build's `name` table still carries the original
  2012 Apache 2.0 notice, while the project later moved to the OFL and ONLYOFFICE ships it
  with the OFL text. Both licences allow unmodified redistribution; both texts are included.
- The app serves the same files to its WebView as `@font-face` under their own family names
  (`src/components/spreadsheet/bundledFonts.css`), which is not a renaming of the fonts.

## Coverage

- Carlito: every precomposed Vietnamese letter (146/146: a ă â e ê i o ô ơ u ư y with the five
  tone marks, both cases, plus đ Đ). Of the combining marks only U+031B (horn) is mapped; text
  is NFC-normalised before shaping, so decomposed input still uses the precomposed glyphs.
- Liberation Sans, Serif and Mono: every precomposed Vietnamese letter (146/146) in each of
  the twelve faces, so Vietnamese Arial, Times New Roman and Courier New text is drawn with
  one face.
- Caladea: 58/146 — only the letters in Latin-1 and Latin Extended-A (à á â ã è é ê ì í ò ó ô
  õ ù ú ý ă đ ĩ ũ, both cases). "ơ", "ư" and every letter of Latin Extended Additional
  (ạ ả ấ … ỹ) are missing, as are all combining marks. The engine's per-grapheme fallback
  draws those with Noto Sans, so Vietnamese Cambria text mixes two faces.

## Resolution

The text engine always uses the twin for Calibri, Cambria, Arial, Helvetica, Times New Roman,
Times, Courier New and Courier (`text::DEFAULT_ALIASES`), even when the machine has the
original installed (system fonts, `FontLibrary::load_system_fonts`), so those families lay out
the same everywhere. Other families are used as themselves when installed; a missing one takes
a twin of its class (`text::CLASS_ALIASES`, `text::class_substitute`: Georgia or .VnTime to
Liberation Serif, Tahoma to Liberation Sans, Consolas to Liberation Mono), and Noto Sans only
when its name gives no class. The spreadsheet grids' CSS font chains (`"Arial", "Liberation
Sans", …`) still name the Office family first, so an installed original wins there.

Total size of this directory: about 9.3 MB (Noto Sans 2.0 MB, Fira Mono 0.17 MB, Carlito
2.8 MB, Caladea 0.24 MB, Liberation 4.4 MB, licence texts).
