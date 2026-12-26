//! Puntuar los documentos y quedarse con los mejores.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

use crate::postings::{Cursor, END};

/// Parámetros habituales de BM25: cuánto suma repetir una palabra y cuánto
/// penaliza que el documento sea largo.
const K1: f32 = 1.2;
const B: f32 = 0.75;

/// BM25 de una condición, con todo lo que no depende del documento ya calculado.
pub struct Bm25 {
    rarity: f32,
    fixed: f32,
    per_word: f32,
}

impl Bm25 {
    /// `with`: en cuántos de los `docs` documentos está.
    pub fn new(docs: usize, with: u32, total_len: u64) -> Self {
        let average = (total_len as f32 / docs.max(1) as f32).max(1.0);
        let (docs, with) = (docs as f32, (with as f32).min(docs as f32));
        Bm25 {
            rarity: (1.0 + (docs - with + 0.5) / (with + 0.5)).ln() * (K1 + 1.0),
            fixed: K1 * (1.0 - B),
            per_word: K1 * B / average,
        }
    }

    #[inline]
    pub fn score(&self, times: f32, len: u32) -> f32 {
        self.rarity * times / (times + self.fixed + self.per_word * len as f32)
    }
}

/// Documento y veces que aparece, según lo que vale cada una.
pub type Matches = Vec<(u32, f32)>;

/// Documentos que cumplen una condición, en orden.
pub enum Source<'a> {
    /// Varias formas de una palabra, que cuentan como la misma.
    Forms(Vec<(Cursor<'a>, f32)>),
    /// Ya reunidos, y por dónde va.
    Listed(Matches, usize),
}

impl Source<'_> {
    /// Cuántos son. Puede contar de más si hay varias formas o borrados.
    pub fn count(&self) -> u32 {
        match self {
            Source::Forms(forms) => forms.iter().map(|(c, _)| c.total).sum(),
            Source::Listed(all, _) => all.len() as u32,
        }
    }

    #[inline]
    pub fn doc(&self) -> u32 {
        match self {
            Source::Forms(forms) => forms.iter().map(|(c, _)| c.doc).min().unwrap_or(END),
            Source::Listed(all, at) => all.get(*at).map_or(END, |m| m.0),
        }
    }

    #[inline]
    pub fn times(&self) -> f32 {
        match self {
            Source::Forms(forms) => {
                let doc = self.doc();
                forms.iter().filter(|(c, _)| c.doc == doc).map(|(c, weight)| c.times() * weight).sum()
            }
            Source::Listed(all, at) => all[*at].1,
        }
    }

    #[inline]
    pub fn step(&mut self) {
        let doc = self.doc();
        match self {
            Source::Forms(forms) => forms.iter_mut().filter(|(c, _)| c.doc == doc).for_each(|(c, _)| c.step()),
            Source::Listed(_, at) => *at += 1,
        }
    }

    /// Va al primer documento que sea `target` o posterior.
    #[inline]
    pub fn advance(&mut self, target: u32) {
        match self {
            Source::Forms(forms) => forms.iter_mut().for_each(|(c, _)| c.advance(target)),
            Source::Listed(all, at) => *at += all[*at..].partition_point(|m| m.0 < target),
        }
    }
}

#[derive(PartialEq)]
struct Scored(f32, u32);

impl Eq for Scored {}
impl PartialOrd for Scored {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Scored {
    /// A igual puntuación, mejor el que se añadió antes.
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0).then(other.1.cmp(&self.1))
    }
}

/// Los mejores documentos vistos hasta ahora.
pub struct Best {
    limit: usize,
    /// El peor de ellos, arriba.
    heap: BinaryHeap<Reverse<Scored>>,
    /// Hay que superarla para entrar.
    pub threshold: f32,
}

impl Best {
    pub fn new(limit: usize) -> Self {
        let threshold = if limit == 0 { f32::INFINITY } else { f32::NEG_INFINITY };
        Best { limit, heap: BinaryHeap::new(), threshold }
    }

    /// Los documentos llegan en orden: a igual puntuación, se queda el que ya estaba.
    #[inline]
    pub fn push(&mut self, score: f32, doc: u32) {
        if score <= self.threshold {
            return;
        }
        if self.heap.len() == self.limit {
            self.heap.pop();
        }
        self.heap.push(Reverse(Scored(score, doc)));
        if self.heap.len() == self.limit
            && let Some(Reverse(worst)) = self.heap.peek()
        {
            self.threshold = worst.0;
        }
    }

    pub fn into_sorted(self) -> impl Iterator<Item = (f32, u32)> {
        self.heap.into_sorted_vec().into_iter().map(|Reverse(s)| (s.0, s.1))
    }
}
