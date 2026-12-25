# Security policy

`amba-office` parses office files that people receive from others. A crafted file must never
crash the host, exhaust its memory, read local files, or make network requests. We treat
reports of such problems as security issues.

## Supported versions

Fixes go to the latest commit of the default branch and to these releases:

| Version | Supported |
|---|---|
| Latest minor release | ✅ |
| Previous minor release | ✅ critical fixes for 3 months after the next minor release |
| Older | ❌ |

## Reporting a vulnerability

**Do not open a public issue, discussion or pull request for a vulnerability.**

1. **Preferred:** report it privately through GitHub's private vulnerability reporting: open
   the repository's **Security** tab and choose **Report a vulnerability**
   (`https://github.com/ltdangkhoa/amba-office/security/advisories/new`).
2. There is no security email. If you cannot use GitHub's private reporting, open a public
   issue that asks the maintainer for a private channel, without any detail of the problem.

Please include:

- the crate version or commit;
- a description of the impact;
- a **minimal, synthetic** file that reproduces it, or code that generates one. Never send real
  documents from customers or employers; if the problem only shows with such a file, describe
  its structure instead;
- the smallest code that triggers the problem.

## In scope

- Malicious or malformed xlsx, docx and pptx packages: zip bombs, extreme compression ratios,
  huge or deeply nested XML, entity expansion ("billion laughs"), external entities (XXE),
  path traversal in part names or relationships, recursive or cyclic relationships.
  Packages are capped by `zip_limits::Limits`: by default 10,000 entries, 256 MB per entry
  and 1 GB per package (uncompressed), and a compression ratio of 200:1 for entries over
  1 MB, counted on the bytes actually inflated (error code `package_too_large`). Callers can
  lower them with `open_with_limits`. Entries stored without compression are not capped.
- Panics, infinite loops, stack overflows or unbounded memory use triggered by file content,
  including number-format codes, formulas and conditional-format rules.
- Malicious or malformed compound files (.xls, .doc, .ppt containers): FAT and DIFAT cycles,
  sector chains and sizes outside the file, mini stream offsets, directory cycles or huge
  directories, property set offsets.
- Malicious or malformed binary records inside them: OfficeArt record lengths and nesting,
  property tables, compressed pictures, .ppt user edit chains and persist directories that
  loop or point outside the stream, text style runs.
- Malicious or malformed Word 97–2003 records: FIB offsets, piece tables, formatted disk pages,
  sprm lengths, style and list tables, field nesting.
- Malicious or malformed encrypted packages: rounds of password hashing, lengths of keys and salts,
  and sizes of the content that go past their limits, a changed agile file that opens, and a
  password or key in an error, a log or a debug text.
- Any file access or network request triggered by file content.
- An edit that the verification gate accepts although it changed content outside the declared
  scope, or that produces a file Excel, Word, PowerPoint or LibreOffice cannot open.
- Bugs in the tile decoder that read out of bounds or allocate without limit on hostile input.

## Out of scope

- Vulnerabilities in the host application that embeds the crate, unless the crate causes them.
- Macros (`vbaProject.bin`) and embedded objects: the crate never executes them; it copies them
  unchanged.
- Rendering differences that do not affect safety. Please report those as normal bugs.

## What to expect

| Step | Target |
|---|---|
| Acknowledge the report | within 3 working days |
| First assessment (accepted or not, severity) | within 10 working days |
| Fix or mitigation for a confirmed high or critical issue | within 30 days |
| Public advisory | after a fix is released, coordinated with the reporter |

These are targets of a small team, not guarantees. We credit reporters in the advisory unless
they ask us not to.
