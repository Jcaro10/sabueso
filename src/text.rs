//! Separar el texto en palabras y ponerlas en su forma de búsqueda.

use std::ops::Range;

/// Tildes escritas como un carácter aparte (texto Unicode descompuesto).
fn is_combining(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// Añade una letra en minúscula y sin tilde. La ñ es otra letra: «ano» no es «año».
fn push_folded(out: &mut String, c: char) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    for c in c.to_lowercase() {
        let plain = match c {
            '\u{303}' if out.ends_with('n') => {
                out.pop();
                'ñ'
            }
            c if is_combining(c) => continue,
            'à'..='å' => 'a',
            'ç' => 'c',
            'è'..='ë' => 'e',
            'ì'..='ï' => 'i',
            'ò'..='ö' => 'o',
            'ù'..='ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c => c,
        };
        out.push(plain);
    }
}

/// Llama a `f` con cada palabra, ya normalizada, y su lugar en el texto (bytes).
pub fn for_each_word(text: &str, mut f: impl FnMut(&str, Range<usize>)) {
    let bytes = text.as_bytes();
    let mut word = String::new();
    let (mut start, mut at) = (0, 0);
    while at < bytes.len() {
        // Letras sin tilde seguidas, que son casi todas.
        let run = bytes[at..].iter().take_while(|b| b.is_ascii_alphanumeric()).count();
        if run > 0 {
            if word.is_empty() {
                start = at;
            }
            let from = word.len();
            word.push_str(&text[at..at + run]);
            word[from..].make_ascii_lowercase();
            at += run;
        }
        let Some(c) = text[at..].chars().next() else { break };
        if !c.is_ascii() && (c.is_alphanumeric() || (!word.is_empty() && is_combining(c))) {
            if word.is_empty() {
                start = at;
            }
            push_folded(&mut word, c);
        } else if !word.is_empty() {
            f(&word, start..at);
            word.clear();
        }
        at += c.len_utf8();
    }
    if !word.is_empty() {
        f(&word, start..text.len());
    }
}

pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for_each_word(text, |w, _| out.push(w.to_string()));
    out
}

/// Lugares del texto donde aparece alguna de `terms`, para resaltarlos.
///
/// `terms` son las de [`Results::terms`](crate::Results::terms). Si se escriben
/// a mano, van en minúsculas y sin tildes, como en el índice. Los lugares son
/// bytes de `text`.
///
/// ```
/// let text = "Más café";
/// let places = sabueso::marks(text, &["cafe"]);
/// assert_eq!(&text[places[0].clone()], "café");
/// ```
pub fn marks<S: AsRef<str>>(text: &str, terms: &[S]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    for_each_word(text, |w, place| {
        if terms.iter().any(|t| t.as_ref() == w) {
            out.push(place);
        }
    });
    out
}

/// Posibles singulares y plurales de una palabra ya normalizada.
///
/// Propone de más («casases») porque solo cuentan las que existen en el
/// índice. Así no hace falta recortar las palabras a una raíz, que confundiría
/// «caso» con «casa» o «país» con «pai».
pub fn number_variants(word: &str) -> Vec<String> {
    const MIN: usize = 3;
    let mut out: Vec<String> = Vec::new();
    if word.chars().count() < MIN || !word.chars().all(char::is_alphabetic) {
        return out;
    }
    if let Some(root) = word.strip_suffix("ces") {
        out.push(format!("{root}z"));
    }
    out.extend(["es", "s"].iter().filter_map(|end| word.strip_suffix(end)).map(String::from));
    match word.chars().next_back() {
        Some('z') => out.push(format!("{}ces", &word[..word.len() - 1])),
        Some('a' | 'e' | 'o') => out.push(format!("{word}s")),
        Some('i' | 'u') => out.extend([format!("{word}s"), format!("{word}es")]),
        _ => out.push(format!("{word}es")),
    }
    out.retain(|w| w.chars().count() >= MIN);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_folded() {
        assert_eq!(words("¡El PINGÜINO comió 3 ñames!"), ["el", "pinguino", "comio", "3", "ñames"]);
        assert_eq!(words("nin\u{303}o cancio\u{301}n"), ["niño", "cancion"], "tildes descompuestas");
        assert_eq!(words(" \u{301} — "), Vec::<String>::new());
    }

    #[test]
    fn places_are_bytes_of_the_text() {
        let text = "Más café, CAFÉ y té";
        let found: Vec<&str> = marks(text, &["cafe"]).into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["café", "CAFÉ"]);
    }

    #[test]
    fn singular_and_plural() {
        for (one, many) in [
            ("casa", "casas"),
            ("luz", "luces"),
            ("dulce", "dulces"),
            ("cancion", "canciones"),
            ("pais", "paises"),
            ("mes", "meses"),
            ("cafe", "cafes"),
            ("tabu", "tabues"),
            ("papel", "papeles"),
        ] {
            assert!(number_variants(one).contains(&many.to_string()), "{one} → {many}");
            assert!(number_variants(many).contains(&one.to_string()), "{many} → {one}");
        }
        assert!(!number_variants("caso").contains(&"casa".to_string()));
        assert!(!number_variants("mes").contains(&"me".to_string()));
    }
}
