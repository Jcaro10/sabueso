//! Palabras parecidas a otra: distancia de edición con un tope.

use crate::segment::Step;

/// Erratas que se perdonan según el largo de la palabra.
pub fn allowed_typos(word: &str) -> u8 {
    match word.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Palabras del diccionario a `max` erratas o menos de `word`, con cuántas.
/// Una errata es una letra de más, de menos, cambiada, o dos vecinas al revés.
///
/// También valen los principios de `word` que tengan un largo de `ends`: así
/// «papel» y «papeles» se buscan a la vez.
///
/// `next` recorre el diccionario en orden: las palabras seguidas comparten el
/// principio, y esas filas de la tabla no se vuelven a calcular. Si un
/// principio ya no puede servir, se saltan todas las que empiezan así.
pub fn similar<'a>(
    mut next: impl FnMut(Step) -> Option<&'a str>,
    word: &str,
    ends: &[usize],
    max: u8,
) -> Vec<(&'a str, u8)> {
    let word: Vec<char> = word.chars().collect();
    let width = word.len() + 1;
    let mut out = Vec::new();
    // Fila `i`: distancia entre las `i` primeras letras y cada principio de `word`.
    let mut rows: Vec<u8> = (0..width).map(|j| j.min(255) as u8).collect();
    let mut letters: Vec<char> = Vec::new();
    let mut found = next(Step::Next);
    'words: while let Some(term) = found {
        let mut chars = term.char_indices();
        let mut common = 0;
        let mut rest = chars.clone();
        while let Some((_, c)) = rest.next()
            && letters.get(common) == Some(&c)
        {
            common += 1;
            chars = rest.clone();
        }
        letters.truncate(common);
        for (at, c) in chars {
            letters.push(c);
            let i = letters.len();
            if rows.len() < (i + 1) * width {
                rows.resize((i + 1) * width, 0);
            }
            let (before, row) = rows.split_at_mut(i * width);
            let above = &before[(i - 1) * width..];
            row[0] = i.min(255) as u8;
            let mut useful = row[0] <= max;
            for j in 1..width {
                let mut d = above[j - 1].saturating_add((word[j - 1] != c) as u8);
                d = d.min(above[j].saturating_add(1)).min(row[j - 1].saturating_add(1));
                if i > 1 && j > 1 && c == word[j - 2] && letters[i - 2] == word[j - 1] {
                    d = d.min(before[(i - 2) * width + j - 2].saturating_add(1));
                }
                row[j] = d;
                // O falta la segunda de dos letras al revés, que mira dos filas atrás.
                useful |= d <= max || (j > 1 && c == word[j - 1] && above[j - 2] < max);
            }
            if !useful {
                found = next(Step::Skip(&term[..at + c.len_utf8()]));
                continue 'words;
            }
        }
        let last = &rows[letters.len() * width..];
        if let Some(d) = ends.iter().map(|j| last[*j]).min().filter(|d| *d <= max) {
            out.push((term, d));
        }
        found = next(Step::Next);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn similar<'a>(all: &[&'a str], word: &str, max: u8) -> Vec<(&'a str, u8)> {
        let mut at = 0;
        let next = |step: Step| {
            if let Step::Skip(prefix) = step {
                while all.get(at).is_some_and(|t| t.starts_with(prefix)) {
                    at += 1;
                }
            }
            at += 1;
            all.get(at - 1).copied()
        };
        super::similar(next, word, &[word.chars().count()], max)
    }

    /// La misma distancia, sin atajos.
    fn distance(a: &str, b: &str) -> usize {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
        for i in 0..=a.len() {
            for j in 0..=b.len() {
                d[i][j] = if i == 0 || j == 0 {
                    i + j
                } else {
                    let mut x = (d[i - 1][j] + 1).min(d[i][j - 1] + 1);
                    x = x.min(d[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
                    if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                        x = x.min(d[i - 2][j - 2] + 1);
                    }
                    x
                };
            }
        }
        d[a.len()][b.len()]
    }

    #[test]
    fn kinds_of_typo() {
        let all = ["huerta", "huerto", "huertos", "huevo", "puerto"];
        assert_eq!(similar(&all, "huetro", 1), [("huerto", 1)]);
        assert_eq!(similar(&all, "huerto", 1), [("huerta", 1), ("huerto", 0), ("huertos", 1), ("puerto", 1)]);
    }

    #[test]
    fn same_as_without_shortcuts() {
        // Todas las palabras de hasta cinco letras con «a», «b» y «ñ».
        let mut all = vec![String::new()];
        let mut from = 0;
        for _ in 0..5 {
            let to = all.len();
            for i in from..to {
                for c in ['a', 'b', 'ñ'] {
                    all.push(format!("{}{c}", all[i]));
                }
            }
            from = to;
        }
        all.sort();
        for word in ["ab", "abñ", "baab", "ñabba", "ccc"] {
            for max in 0..=2 {
                let expected: Vec<(&str, u8)> =
                    all.iter().map(|t| (t.as_str(), distance(t, word) as u8)).filter(|(_, d)| *d <= max).collect();
                assert_eq!(
                    similar(&all.iter().map(String::as_str).collect::<Vec<_>>(), word, max),
                    expected,
                    "{word} {max}"
                );
            }
        }
    }
}
