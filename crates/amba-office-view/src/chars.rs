//! What a character is to a caret that moves by words.

/// An inline picture's character in the text. A caret steps over it; copied text leaves it out.
pub(crate) const PICTURE: char = '\u{FFFC}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    Word,
    Space,
    Other,
}

/// An accent or another mark that belongs to the letter before it.
fn mark(c: char) -> bool {
    matches!(c,
        '\u{300}'..='\u{36F}'
        | '\u{483}'..='\u{489}'
        | '\u{591}'..='\u{5BD}'
        | '\u{610}'..='\u{61A}'
        | '\u{64B}'..='\u{65F}'
        | '\u{93C}'
        | '\u{94D}'
        | '\u{E47}'..='\u{E4E}'
        | '\u{1AB0}'..='\u{1AFF}'
        | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}'
        | '\u{FE00}'..='\u{FE0F}'
        | '\u{FE20}'..='\u{FE2F}')
}

/// Letters, digits and marks make a word.
pub(crate) fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || mark(c)
}

pub(crate) fn apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’')
}

/// Whether a sign between two digits is part of the number: "1.234,5".
pub(crate) fn in_number(c: char) -> bool {
    matches!(c, '.' | ',')
}

/// The class of the characters a caret steps over in one go.
pub(crate) fn class_of(step: &[char]) -> Class {
    if step.iter().all(|c| in_word(*c)) && !step.is_empty() {
        Class::Word
    } else if step.iter().all(|c| c.is_whitespace()) {
        Class::Space
    } else {
        Class::Other
    }
}

/// A sign of punctuation, which takes no space before it.
pub(crate) fn punctuation(c: char) -> bool {
    match c {
        '$' | '+' | '<' | '=' | '>' | '^' | '`' | '|' | '~' => false,
        c if c.is_ascii() => c.is_ascii_punctuation(),
        '\u{2044}' | '\u{2052}' => false,
        c => matches!(c,
            '¡' | '§' | '«' | '¶' | '·' | '»' | '¿'
            | '\u{2010}'..='\u{2027}'
            | '\u{2030}'..='\u{205E}'
            | '\u{3001}'..='\u{3003}'
            | '\u{3008}'..='\u{3011}'
            | '\u{3014}'..='\u{301F}'
            | '\u{FF01}'..='\u{FF03}'
            | '\u{FF05}'..='\u{FF0A}'
            | '\u{FF0C}'..='\u{FF0F}'
            | '\u{FF1A}' | '\u{FF1B}' | '\u{FF1F}' | '\u{FF20}'
            | '\u{FF3B}'..='\u{FF3D}'
            | '\u{FF5B}' | '\u{FF5D}'),
    }
}

/// A character of a script written from right to left, or one that turns the text after it.
pub(crate) fn right_to_left(c: char) -> bool {
    matches!(c,
        '\u{590}'..='\u{8FF}'
        | '\u{200F}'
        | '\u{202B}'
        | '\u{202E}'
        | '\u{2067}'
        | '\u{2068}'
        | '\u{FB1D}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFE}'
        | '\u{10800}'..='\u{10FFF}'
        | '\u{1E800}'..='\u{1EFFF}')
}
