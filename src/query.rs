//! Lo que escribe la persona: palabras, `"frase exacta"` y `-excluir`.

use crate::text;

#[derive(Debug, PartialEq)]
pub enum Clause {
    Word {
        text: String,
        /// Puede estar a medio escribir: es lo último y no le sigue un espacio.
        unfinished: bool,
    },
    Phrase(Vec<String>),
}

#[derive(Debug, Default, PartialEq)]
pub struct Query {
    pub wanted: Vec<Clause>,
    pub excluded: Vec<Clause>,
}

pub fn parse(query: &str) -> Query {
    let mut out = Query::default();
    let mut rest = query.trim_start();
    while !rest.is_empty() {
        let (not, body) = match rest.strip_prefix('-') {
            Some(b) => (true, b),
            None => (false, rest),
        };
        // Sin cerrar, las comillas llegan hasta el final.
        let quoted = body.strip_prefix('"');
        let (value, next) = match quoted {
            Some(b) => b.split_once('"').unwrap_or((b, "")),
            None => body.split_at(body.find(char::is_whitespace).unwrap_or(body.len())),
        };
        let unfinished = quoted.is_none() && next.is_empty() && value.ends_with(char::is_alphanumeric);
        rest = next.trim_start();
        let mut words = text::words(value);
        let clause = match words.len() {
            0 => continue,
            1 if quoted.is_none() => Clause::Word { text: words.remove(0), unfinished },
            // «físico-químico» son dos palabras seguidas.
            _ => Clause::Phrase(words),
        };
        if not { &mut out.excluded } else { &mut out.wanted }.push(clause);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clauses() {
        let word = |t: &str, unfinished| Clause::Word { text: t.into(), unfinished };
        let phrase = |t: &str| Clause::Phrase(t.split(' ').map(String::from).collect());
        assert_eq!(
            parse(r#"Árbol "La Casa" -perro -"el gato" físico-químico hue"#),
            Query {
                wanted: vec![word("arbol", false), phrase("la casa"), phrase("fisico quimico"), word("hue", true)],
                excluded: vec![word("perro", false), phrase("el gato")],
            }
        );
        assert_eq!(parse("hue ").wanted, [word("hue", false)], "con espacio, la palabra está completa");
        assert_eq!(parse("\"hue").wanted, [phrase("hue")], "comillas sin cerrar");
        assert_eq!(parse(" - \"\" -- ¿? "), Query::default());
    }
}
