//! Los dos sitios donde vive el índice.
//!
//! Lo recién añadido va a [`Fresh`], fácil de ampliar. Cada cierto tiempo se
//! junta todo en un [`Frozen`], que no se modifica: diccionario ordenado y
//! listas seguidas en memoria, compactos y rápidos de recorrer.

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::ops::Bound;

use crate::postings::{self, BLOCK, Block, Cursor, END, List, TITLE_EXTRA};

/// Por dónde seguir en un diccionario ordenado.
pub enum Step<'a> {
    Next,
    /// Pasar todas las palabras que empiezan así.
    Skip(&'a str),
}

/// Diccionario y listas que ya no cambian.
#[derive(Default)]
pub struct Frozen {
    /// Las palabras en orden, una detrás de otra, y dónde acaba cada una.
    text: String,
    ends: Vec<u32>,
    /// Dónde empieza en `docs` lo de cada palabra: cuántos documentos, su
    /// lugar en `positions` y en `blocks`, y los documentos.
    starts: Vec<u32>,
    docs: Vec<u8>,
    positions: Vec<u8>,
    blocks: Vec<Block>,
}

fn offset(n: usize) -> u32 {
    u32::try_from(n).expect("el índice no puede pasar de 4 GB")
}

impl Frozen {
    fn len(&self) -> usize {
        self.ends.len()
    }

    fn term(&self, i: usize) -> &str {
        let from = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.text[from..self.ends[i] as usize]
    }

    /// Primera palabra desde `from` para la que `before` ya no se cumple.
    /// Busca a saltos cada vez mayores: suele estar cerca.
    fn seek(&self, from: usize, before: impl Fn(&str) -> bool) -> usize {
        let (mut low, mut jump) = (from, 1);
        while low + jump <= self.len() && before(self.term(low + jump - 1)) {
            low += jump;
            jump *= 2;
        }
        let mut high = (low + jump - 1).min(self.len());
        while low < high {
            let middle = (low + high) / 2;
            if before(self.term(middle)) { low = middle + 1 } else { high = middle }
        }
        low
    }

    fn position(&self, word: &str) -> usize {
        let (mut low, mut high) = (0, self.len());
        while low < high {
            let middle = (low + high) / 2;
            if self.term(middle) < word { low = middle + 1 } else { high = middle }
        }
        low
    }

    fn list(&self, i: usize) -> List<'_> {
        let end = self.starts.get(i + 1).map_or(self.docs.len(), |s| *s as usize);
        let mut at = self.starts[i] as usize;
        let count = postings::read(&self.docs, &mut at);
        let positions = &self.positions[postings::read(&self.docs, &mut at) as usize..];
        let blocks = if count > BLOCK {
            let first = postings::read(&self.docs, &mut at) as usize;
            &self.blocks[first..first + count.div_ceil(BLOCK) as usize]
        } else {
            &[]
        };
        List { count, blocks, docs: &self.docs[at..end], positions }
    }

    pub fn get(&self, word: &str) -> Option<List<'_>> {
        let i = self.position(word);
        (i < self.len() && self.term(i) == word).then(|| self.list(i))
    }

    pub fn starting_with<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a str> {
        (self.position(prefix)..self.len()).map(|i| self.term(i)).take_while(move |t| t.starts_with(prefix))
    }

    /// Recorre las palabras en orden, con saltos.
    pub fn walk<'a>(&'a self) -> impl FnMut(Step<'_>) -> Option<&'a str> {
        let mut next = 0;
        move |step| {
            if let Step::Skip(prefix) = step {
                next = self.seek(next, |t| t.starts_with(prefix));
            }
            next += 1;
            (next <= self.len()).then(|| self.term(next - 1))
        }
    }
}

/// Construye un [`Frozen`] palabra a palabra, en orden.
#[derive(Default)]
struct Builder {
    out: Frozen,
    /// Lo que se lleva de la palabra actual.
    docs: Vec<u8>,
    count: u32,
    last_doc: u32,
    positions_start: usize,
    blocks_start: usize,
    max_times: u32,
    min_len: u32,
}

impl Builder {
    fn push(&mut self, doc: u32, from: &mut Cursor, len: u32) {
        if self.count.is_multiple_of(BLOCK) {
            (self.max_times, self.min_len) = (0, u32::MAX);
        }
        postings::write_doc(&mut self.docs, doc - self.last_doc, from.count, from.title);
        self.out.positions.extend_from_slice(from.raw_positions());
        self.last_doc = doc;
        self.count += 1;
        self.max_times = self.max_times.max(from.count + TITLE_EXTRA * from.title);
        self.min_len = self.min_len.min(len);
        if self.count.is_multiple_of(BLOCK) {
            self.end_block();
        }
    }

    fn end_block(&mut self) {
        self.out.blocks.push(Block {
            last_doc: self.last_doc,
            docs_end: offset(self.docs.len()),
            positions_end: offset(self.out.positions.len() - self.positions_start),
            max_times: self.max_times,
            min_len: self.min_len,
        });
    }

    fn end_term(&mut self, word: &str) {
        if self.count > BLOCK {
            if !self.count.is_multiple_of(BLOCK) {
                self.end_block();
            }
        } else {
            self.out.blocks.truncate(self.blocks_start);
        }
        if self.count > 0 {
            let out = &mut self.out;
            out.text.push_str(word);
            out.ends.push(offset(out.text.len()));
            out.starts.push(offset(out.docs.len()));
            postings::write(&mut out.docs, self.count);
            postings::write(&mut out.docs, offset(self.positions_start));
            if self.count > BLOCK {
                postings::write(&mut out.docs, offset(self.blocks_start));
            }
            out.docs.append(&mut self.docs);
        }
        (self.count, self.last_doc) = (0, 0);
        self.positions_start = self.out.positions.len();
        self.blocks_start = self.out.blocks.len();
    }

    fn finish(mut self) -> Frozen {
        self.out.text.shrink_to_fit();
        self.out.ends.shrink_to_fit();
        self.out.starts.shrink_to_fit();
        self.out.docs.shrink_to_fit();
        self.out.positions.shrink_to_fit();
        self.out.blocks.shrink_to_fit();
        self.out
    }
}

/// Función de dispersión rápida para palabras cortas.
#[derive(Default)]
struct WordHasher(u64);

impl Hasher for WordHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut n = [0; 8];
            n[..chunk.len()].copy_from_slice(chunk);
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(n)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }

    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

#[derive(Default)]
struct Growing {
    count: u32,
    last_doc: u32,
    docs: Vec<u8>,
    positions: Vec<u8>,
}

impl Growing {
    fn list(&self) -> List<'_> {
        List { count: self.count, blocks: &[], docs: &self.docs, positions: &self.positions }
    }
}

/// Lo añadido desde la última vez que se juntó todo.
#[derive(Default)]
pub struct Fresh {
    ids: HashMap<Box<str>, u32, BuildHasherDefault<WordHasher>>,
    /// Las mismas palabras, en orden.
    sorted: BTreeMap<Box<str>, u32>,
    lists: Vec<Growing>,
    /// Palabras del documento que se está añadiendo: cuál, en los 32 bits
    /// altos, y dónde.
    doc: Vec<u64>,
    /// Palabras añadidas en total, con repeticiones.
    pub words: usize,
}

impl Fresh {
    /// Una palabra del documento actual.
    pub fn word(&mut self, word: &str, position: u32) {
        let id = match self.ids.get(word) {
            Some(id) => *id,
            None => {
                let id = self.lists.len() as u32;
                self.lists.push(Growing::default());
                self.ids.insert(word.into(), id);
                self.sorted.insert(word.into(), id);
                id
            }
        };
        self.doc.push(u64::from(id) << 32 | u64::from(position));
    }

    /// Termina el documento actual. Sus primeras `title_len` palabras son el título.
    pub fn end_doc(&mut self, doc: u32, title_len: u32) {
        self.words += self.doc.len();
        self.doc.sort_unstable();
        for places in self.doc.chunk_by(|a, b| a >> 32 == b >> 32) {
            let list = &mut self.lists[(places[0] >> 32) as usize];
            let title = places.partition_point(|p| (*p as u32) < title_len);
            postings::write_doc(&mut list.docs, doc - list.last_doc, places.len() as u32, title as u32);
            list.last_doc = doc;
            list.count += 1;
            let mut last = 0;
            for p in places.iter().map(|p| *p as u32) {
                postings::write(&mut list.positions, p - last);
                last = p;
            }
        }
        self.doc.clear();
    }

    pub fn get(&self, word: &str) -> Option<List<'_>> {
        self.ids.get(word).map(|id| self.lists[*id as usize].list())
    }

    pub fn starting_with<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a str> {
        let from = self.sorted.range::<str, _>((Bound::Included(prefix), Bound::Unbounded));
        from.map(|(t, _)| &**t).take_while(move |t| t.starts_with(prefix))
    }

    /// Recorre las palabras en orden, con saltos.
    pub fn walk<'a>(&'a self) -> impl FnMut(Step<'_>) -> Option<&'a str> {
        let mut all = self.sorted.range::<str, _>(..);
        move |step| {
            if let Step::Skip(prefix) = step {
                // El último carácter posible, que no forma parte de ninguna palabra.
                let after = format!("{prefix}{}", char::MAX);
                all = self.sorted.range::<str, _>((Bound::Excluded(after.as_str()), Bound::Unbounded));
            }
            all.next().map(|(t, _)| &**t)
        }
    }
}

/// Junta las dos partes. `renumber` da el número nuevo de cada documento y su
/// largo, o nada si está borrado.
pub fn merge(frozen: &Frozen, fresh: &Fresh, renumber: impl Fn(u32) -> Option<(u32, u32)>) -> Frozen {
    let mut out = Builder::default();
    let mut added = fresh.sorted.iter().peekable();
    let mut i = 0;
    loop {
        let old = (i < frozen.len()).then(|| frozen.term(i));
        let new = added.peek().map(|(t, _)| &***t);
        let Some(word) = old.into_iter().chain(new).min() else { return out.finish() };
        let old = (old == Some(word)).then(|| {
            i += 1;
            frozen.list(i - 1)
        });
        let new = added.next_if(|(t, _)| ***t == *word).map(|(_, id)| fresh.lists[*id as usize].list());
        for list in old.into_iter().chain(new) {
            let mut c = Cursor::new(list, None);
            while c.doc != END {
                if let Some((doc, len)) = renumber(c.doc) {
                    out.push(doc, &mut c, len);
                }
                c.step();
            }
        }
        out.end_term(word);
    }
}
