//! El índice: añadir, quitar y buscar documentos.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::fuzzy;
use crate::postings::{Cursor, END, TITLE_EXTRA};
use crate::query::{self, Clause};
use crate::ranking::{Best, Bm25, Matches, Source};
use crate::segment::{self, Fresh, Frozen};
use crate::text;

/// Lo que vale encontrar otra forma en lugar de la palabra escrita.
const NUMBER_WEIGHT: f32 = 0.9;
const PREFIX_WEIGHT: f32 = 0.6;
const TYPO_WEIGHT: f32 = 0.5;
/// Letras a partir de las que se completa la última palabra.
const MIN_PREFIX: usize = 2;
/// A partir de estas formas de una palabra, sale mejor reunirlas antes.
const MANY_FORMS: usize = 4;
/// Palabras nuevas y documentos borrados que se dejan sin juntar como mínimo.
const FEW_WORDS: usize = 1 << 18;
const FEW_GAPS: usize = 64;

/// Largo de un documento borrado.
const DELETED: u32 = u32::MAX;

/// Índice de búsqueda en memoria.
#[derive(Default)]
pub struct Index {
    frozen: Frozen,
    fresh: Fresh,
    /// Palabras que había en `frozen` al hacerlo, con repeticiones.
    frozen_words: usize,
    /// De cada documento: clave, palabras en total y palabras del título.
    keys: Vec<Arc<str>>,
    lens: Vec<u32>,
    title_lens: Vec<u32>,
    by_key: HashMap<Arc<str>, u32>,
    total_len: u64,
}

/// Un documento encontrado.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Hit<'a> {
    /// La clave con la que se añadió.
    pub key: &'a str,
    /// Solo sirve para comparar dentro de una misma búsqueda.
    pub score: f32,
}

/// Lo que devuelve [`Index::search`].
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Results<'a> {
    /// Los mejores, de más a menos relevante.
    pub hits: Vec<Hit<'a>>,
    /// Documentos encontrados, aunque no se devuelvan todos.
    pub total: usize,
    /// Palabras del índice que se han buscado, para resaltarlas con
    /// [`marks`](crate::marks).
    pub terms: Vec<String>,
    /// Si alguna palabra no estaba y se han buscado las parecidas.
    pub corrected: bool,
}

impl Index {
    /// Un índice vacío.
    pub fn new() -> Self {
        Self::default()
    }

    /// Documentos en el índice.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Si no hay ningún documento.
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// Añade un documento. Si ya había uno con esa clave, lo sustituye.
    pub fn add(&mut self, key: &str, title: &str, body: &str) {
        self.remove(key);
        let id = self.keys.len() as u32;
        let mut next = 0;
        text::for_each_word(title, |w, _| {
            self.fresh.word(w, next);
            next += 1;
        });
        let title_len = next;
        // Un hueco, para que una frase no empiece en el título y siga en el texto.
        next += 1;
        text::for_each_word(body, |w, _| {
            self.fresh.word(w, next);
            next += 1;
        });
        self.fresh.end_doc(id, title_len);
        let len = next - 1;
        self.total_len += u64::from(len);
        let key: Arc<str> = key.into();
        self.keys.push(key.clone());
        self.lens.push(len);
        self.title_lens.push(title_len);
        self.by_key.insert(key, id);
        if self.fresh.words > FEW_WORDS.max(self.frozen_words / 2) {
            self.optimize();
        }
    }

    /// Quita un documento. Devuelve si estaba.
    pub fn remove(&mut self, key: &str) -> bool {
        let Some(id) = self.by_key.remove(key) else { return false };
        let len = std::mem::replace(&mut self.lens[id as usize], DELETED);
        self.total_len -= u64::from(len);
        if self.gaps() > FEW_GAPS.max(self.len() / 4) {
            self.optimize();
        }
        true
    }

    /// Documentos borrados que siguen en las listas.
    fn gaps(&self) -> usize {
        self.keys.len() - self.by_key.len()
    }

    /// Deja el índice en su forma más compacta y rápida.
    ///
    /// Ocurre solo cada cierto número de cambios. Conviene llamarla después de
    /// añadir muchos documentos de golpe.
    pub fn optimize(&mut self) {
        let mut ids = vec![DELETED; self.keys.len()];
        let mut next = 0;
        for (id, len) in ids.iter_mut().zip(&self.lens) {
            if *len != DELETED {
                *id = next;
                next += 1;
            }
        }
        self.frozen = segment::merge(&self.frozen, &self.fresh, |doc| {
            let len = self.lens[doc as usize];
            (len != DELETED).then(|| (ids[doc as usize], len))
        });
        self.fresh = Fresh::default();
        self.frozen_words = self.total_len as usize;
        if self.gaps() > 0 {
            let mut alive = ids.iter().map(|id| *id != DELETED);
            self.keys.retain(|_| alive.next() == Some(true));
            let mut alive = ids.iter().map(|id| *id != DELETED);
            self.title_lens.retain(|_| alive.next() == Some(true));
            self.lens.retain(|len| *len != DELETED);
            for id in self.by_key.values_mut() {
                *id = ids[*id as usize];
            }
        }
    }

    /// Busca documentos que cumplan todas las condiciones.
    ///
    /// - `huerto casa`: las dos palabras, en singular o plural y sin mirar tildes.
    /// - `hue`: la última palabra se completa si no le sigue un espacio.
    /// - `"huerto en casa"`: la frase tal cual.
    /// - `-riego`: sin esa palabra.
    ///
    /// Si una palabra no está en ningún documento, se buscan las parecidas.
    ///
    /// Las exclusiones quitan resultados de lo demás que se busca: una consulta
    /// vacía o solo con exclusiones (`-riego`) no encuentra nada.
    ///
    /// Con `limit` 0 no se devuelve ningún documento, pero `total` los cuenta.
    pub fn search(&self, query: &str, limit: usize) -> Results<'_> {
        let query = query::parse(query);
        let (mut terms, mut corrected) = (Vec::new(), false);
        let mut wanted: Vec<(Source, Bm25)> = Vec::new();
        for clause in &query.wanted {
            let source = self.source(clause, true, &mut terms, &mut corrected);
            let bm25 = Bm25::new(self.len(), source.count(), self.total_len);
            wanted.push((source, bm25));
        }
        // La más rara manda: las demás solo se miran en sus documentos.
        wanted.sort_by_key(|(s, _)| s.count());
        let mut excluded: Vec<Source> =
            query.excluded.iter().map(|c| self.source(c, false, &mut Vec::new(), &mut false)).collect();

        let mut best = Best::new(limit);
        let mut total = 0;
        if let [(Source::Forms(forms), bm25)] = &mut wanted[..]
            && let [(cursor, weight)] = &mut forms[..]
            && excluded.is_empty()
            && self.gaps() == 0
        {
            // Lo más común. Se saltan los bloques que no pueden mejorar lo que hay.
            total = cursor.total as usize;
            while cursor.doc != END {
                best.push(bm25.score(cursor.times() * *weight, self.lens[cursor.doc as usize]), cursor.doc);
                cursor.skip_blocks(|b| {
                    // Un poco más, por el redondeo.
                    bm25.score(b.max_times as f32 * *weight, b.min_len) * 1.00001 <= best.threshold
                });
                cursor.step();
            }
        } else if let Some(((first, first_bm25), others)) = wanted.split_first_mut() {
            'docs: while first.doc() != END {
                let doc = first.doc();
                for (other, _) in others.iter_mut() {
                    other.advance(doc);
                    if other.doc() != doc {
                        // Puede ser `END`: entonces se acaba.
                        first.advance(other.doc());
                        continue 'docs;
                    }
                }
                let len = self.lens[doc as usize];
                let out = len == DELETED
                    || excluded.iter_mut().any(|s| {
                        s.advance(doc);
                        s.doc() == doc
                    });
                if !out {
                    total += 1;
                    let rest: f32 = others.iter().map(|(s, bm25)| bm25.score(s.times(), len)).sum();
                    best.push(first_bm25.score(first.times(), len) + rest, doc);
                }
                first.step();
            }
        }
        let hits = best.into_sorted().map(|(score, id)| Hit { key: &self.keys[id as usize], score }).collect();
        terms.sort();
        terms.dedup();
        Results { hits, total, terms, corrected }
    }

    fn cursor(&self, word: &str) -> Option<Cursor<'_>> {
        match (self.frozen.get(word), self.fresh.get(word)) {
            (Some(old), new) => Some(Cursor::new(old, new)),
            (None, new) => new.map(|new| Cursor::new(new, None)),
        }
    }

    /// Como [`Index::cursor`], desde el primer documento sin borrar, si lo hay.
    fn used(&self, word: &str) -> Option<Cursor<'_>> {
        let mut c = self.cursor(word)?;
        while c.doc != END && self.lens[c.doc as usize] == DELETED {
            c.step();
        }
        (c.doc != END).then_some(c)
    }

    /// Documentos que cumplen una condición. Con `flexible` también valen
    /// palabras a medio escribir y con erratas. Añade a `terms` las palabras
    /// del índice que se buscan, y avisa en `corrected` si hubo erratas.
    fn source(&self, clause: &Clause, flexible: bool, terms: &mut Vec<String>, corrected: &mut bool) -> Source<'_> {
        let (word, unfinished) = match clause {
            Clause::Phrase(words) => {
                let found = self.phrase(words);
                if !found.is_empty() {
                    terms.extend(words.iter().cloned());
                }
                return Source::Listed(found, 0);
            }
            Clause::Word { text, unfinished } => (text, *unfinished),
        };
        let written: Vec<String> = std::iter::once(word.clone()).chain(text::number_variants(word)).collect();
        let mut forms: Vec<(Cursor, f32)> = Vec::new();
        let mut find = |term: &str, weight: f32| {
            if let Some(cursor) = self.used(term) {
                forms.push((cursor, weight));
                terms.push(term.to_string());
            }
        };
        for (i, form) in written.iter().enumerate() {
            find(form, if i == 0 { 1.0 } else { NUMBER_WEIGHT });
        }
        if flexible && unfinished && word.chars().count() >= MIN_PREFIX {
            let mut longer: Vec<&str> = self.frozen.starting_with(word).chain(self.fresh.starting_with(word)).collect();
            longer.sort_unstable();
            longer.dedup();
            longer.retain(|t| !written.iter().any(|w| w == t));
            longer.into_iter().for_each(|t| find(t, PREFIX_WEIGHT));
        }
        if forms.is_empty() && flexible {
            for (term, typos) in self.similar(word, written) {
                if let Some(cursor) = self.used(term) {
                    *corrected = true;
                    forms.push((cursor, TYPO_WEIGHT / f32::from(typos.max(1))));
                    terms.push(term.to_string());
                }
            }
        }
        if forms.len() > MANY_FORMS { Source::Listed(gather(forms), 0) } else { Source::Forms(forms) }
    }

    /// Palabras del índice parecidas a `word` o a su singular o plural
    /// («semila» es «semillas»), que vienen en `written`.
    fn similar(&self, word: &str, mut written: Vec<String>) -> BTreeMap<&str, u8> {
        let max = fuzzy::allowed_typos(word);
        if max == 0 {
            return BTreeMap::new();
        }
        // Las que son principio de otra se buscan a la vez que ella.
        written.sort_by_key(|w| std::cmp::Reverse(w.len()));
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for w in written {
            let len = w.chars().count();
            match groups.iter_mut().find(|(longest, _)| longest.starts_with(&w)) {
                Some((_, ends)) => ends.push(len),
                None => groups.push((w, vec![len])),
            }
        }
        let mut closest: BTreeMap<&str, u8> = BTreeMap::new();
        for (longest, ends) in &groups {
            let old = fuzzy::similar(self.frozen.walk(), longest, ends, max);
            let new = fuzzy::similar(self.fresh.walk(), longest, ends, max);
            for (term, typos) in old.into_iter().chain(new) {
                closest.entry(term).and_modify(|x| *x = typos.min(*x)).or_insert(typos);
            }
        }
        closest
    }

    /// Documentos con las palabras seguidas.
    fn phrase(&self, words: &[String]) -> Matches {
        let mut out = Matches::new();
        // Cada palabra con su lugar en la frase, primero la más rara.
        let mut cursors = Vec::new();
        for (i, w) in words.iter().enumerate() {
            let Some(c) = self.cursor(w) else { return out };
            cursors.push((c, i as u32));
        }
        cursors.sort_by_key(|(c, _)| c.total);
        let Some(((first, first_place), others)) = cursors.split_first_mut() else { return out };
        let (mut starts, mut positions) = (Vec::new(), Vec::new());
        'docs: while first.doc != END {
            let doc = first.doc;
            for (c, _) in others.iter_mut() {
                c.advance(doc);
                if c.doc != doc {
                    let next = c.doc;
                    first.advance(next);
                    continue 'docs;
                }
            }
            if self.lens[doc as usize] != DELETED {
                // Dónde podría empezar la frase, según cada palabra.
                first.positions(&mut starts);
                starts.retain_mut(|p| p.checked_sub(*first_place).map(|start| *p = start).is_some());
                for (c, place) in others.iter_mut() {
                    if starts.is_empty() {
                        break;
                    }
                    c.positions(&mut positions);
                    starts.retain(|p| positions.binary_search(&(p + *place)).is_ok());
                }
                if !starts.is_empty() {
                    let title = starts.partition_point(|p| *p < self.title_lens[doc as usize]);
                    out.push((doc, (starts.len() as u32 + TITLE_EXTRA * title as u32) as f32));
                }
            }
            first.step();
        }
        out
    }
}

/// Reúne muchas formas de una palabra en una sola lista.
fn gather(cursors: Vec<(Cursor, f32)>) -> Matches {
    let mut out = Matches::new();
    for (mut c, weight) in cursors {
        while c.doc != END {
            out.push((c.doc, c.times() * weight));
            c.step();
        }
    }
    out.sort_by_key(|(doc, _)| *doc);
    out.dedup_by(|next, kept| {
        let same = next.0 == kept.0;
        if same {
            kept.1 += next.1;
        }
        same
    });
    out
}
