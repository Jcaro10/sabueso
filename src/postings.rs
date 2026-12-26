//! En qué documentos y lugares aparece una palabra, en pocos bytes.
//!
//! Hay dos secuencias de números de longitud variable. La de documentos lleva
//! el salto desde el anterior y las veces que aparece; la de posiciones, los
//! saltos entre ellas. Así, quien no necesita las posiciones no las lee.
//!
//! Las listas largas se dividen en bloques que se pueden saltar enteros.

/// Documentos por bloque.
pub const BLOCK: u32 = 128;
/// «No quedan más documentos.»
pub const END: u32 = u32::MAX;
/// Lo que suma de más una aparición en el título, frente a una en el texto.
pub const TITLE_EXTRA: u32 = 4;

pub fn write(bytes: &mut Vec<u8>, mut n: u32) {
    while n >= 0x80 {
        bytes.push(n as u8 | 0x80);
        n >>= 7;
    }
    bytes.push(n as u8);
}

#[inline]
pub fn read(bytes: &[u8], at: &mut usize) -> u32 {
    let b = bytes[*at];
    *at += 1;
    if b < 0x80 {
        return u32::from(b);
    }
    let (mut n, mut shift) = (u32::from(b & 0x7f), 7);
    loop {
        let b = bytes[*at];
        *at += 1;
        n |= u32::from(b & 0x7f) << shift;
        if b < 0x80 {
            return n;
        }
        shift += 7;
    }
}

/// Escribe un documento. Lo más común, una sola vez y en el texto, va en el
/// último bit del salto y no ocupa nada más.
pub fn write_doc(docs: &mut Vec<u8>, gap: u32, count: u32, title: u32) {
    // El salto se desplaza un bit: caben 2³¹ documentos.
    if count == 1 && title == 0 {
        return write(docs, gap << 1 | 1);
    }
    write(docs, gap << 1);
    write(docs, count << 1 | u32::from(title > 0));
    if title > 0 {
        write(docs, title);
    }
}

#[derive(Clone, Copy)]
pub struct Block {
    pub last_doc: u32,
    /// Dónde acaba, desde el principio de la lista.
    pub docs_end: u32,
    pub positions_end: u32,
    /// Lo mejor que puede haber dentro: más apariciones y texto más corto.
    pub max_times: u32,
    pub min_len: u32,
}

/// La lista de una palabra.
#[derive(Clone, Copy)]
pub struct List<'a> {
    /// Cuántos documentos tiene, contando los borrados.
    pub count: u32,
    /// Vacío si la lista es corta.
    pub blocks: &'a [Block],
    pub docs: &'a [u8],
    pub positions: &'a [u8],
}

/// Recorre una lista en orden.
pub struct Cursor<'a> {
    list: List<'a>,
    /// Lista que sigue a esta, con documentos posteriores.
    next: Option<List<'a>>,
    /// Documentos de las dos, contando los borrados.
    pub total: u32,
    at: usize,
    /// Bloque actual, o uno anterior.
    block: usize,
    pub doc: u32,
    pub count: u32,
    pub title: u32,
    positions_at: usize,
    /// Posiciones de documentos anteriores que aún no se han pasado.
    behind: u32,
}

impl<'a> Cursor<'a> {
    /// Empieza ya en el primer documento.
    pub fn new(list: List<'a>, next: Option<List<'a>>) -> Self {
        let total = list.count + next.map_or(0, |l| l.count);
        let mut c =
            Cursor { list, next, total, at: 0, block: 0, doc: 0, count: 0, title: 0, positions_at: 0, behind: 0 };
        c.step();
        c
    }

    #[inline]
    pub fn step(&mut self) {
        if self.at == self.list.docs.len() {
            let Some(next) = self.next.take() else {
                self.doc = END;
                return;
            };
            *self = Cursor { total: self.total, ..Cursor::new(next, None) };
            return;
        }
        self.behind += self.count;
        let gap = read(self.list.docs, &mut self.at);
        self.doc += gap >> 1;
        (self.count, self.title) = (1, 0);
        if gap & 1 == 0 {
            let n = read(self.list.docs, &mut self.at);
            self.count = n >> 1;
            if n & 1 == 1 {
                self.title = read(self.list.docs, &mut self.at);
            }
        }
    }

    /// Va al primer documento que sea `target` o posterior.
    #[inline]
    pub fn advance(&mut self, target: u32) {
        if self.doc >= target {
            return;
        }
        let first = self.block;
        while self.list.blocks.get(self.block).is_some_and(|b| b.last_doc < target) {
            self.block += 1;
        }
        if self.block > first {
            let over = self.list.blocks[self.block - 1];
            if over.docs_end as usize > self.at {
                self.jump(&over);
            }
        }
        while self.doc < target {
            self.step();
        }
    }

    fn jump(&mut self, over: &Block) {
        self.at = over.docs_end as usize;
        self.doc = over.last_doc;
        self.positions_at = over.positions_end as usize;
        (self.count, self.behind) = (0, 0);
    }

    /// Si acaba de terminar un bloque, salta los siguientes mientras `useless`.
    /// Va antes de [`Cursor::step`].
    #[inline]
    pub fn skip_blocks(&mut self, useless: impl Fn(&Block) -> bool) {
        let blocks = self.list.blocks;
        while blocks.get(self.block).is_some_and(|b| b.docs_end as usize <= self.at) {
            self.block += 1;
            while let Some(b) = blocks.get(self.block).filter(|b| useless(b)) {
                self.jump(b);
                self.block += 1;
            }
        }
    }

    /// Posiciones en el documento actual, tal como están guardadas.
    pub fn raw_positions(&mut self) -> &'a [u8] {
        let bytes = self.list.positions;
        // Cada número acaba en un byte menor que 0x80. De ocho en ocho si se puede.
        let pass = |mut at: usize, mut n: u32| {
            while n >= 8
                && let Some(eight) = bytes.get(at..at + 8)
            {
                let eight = u64::from_le_bytes(eight.try_into().unwrap_or_default());
                n -= (!eight & 0x8080_8080_8080_8080).count_ones();
                at += 8;
            }
            while n > 0 {
                n -= u32::from(bytes[at] < 0x80);
                at += 1;
            }
            at
        };
        self.positions_at = pass(self.positions_at, std::mem::take(&mut self.behind));
        &bytes[self.positions_at..pass(self.positions_at, self.count)]
    }

    pub fn positions(&mut self, out: &mut Vec<u32>) {
        out.clear();
        let bytes = self.raw_positions();
        let (mut at, mut last) = (0, 0);
        while at < bytes.len() {
            last += read(bytes, &mut at);
            out.push(last);
        }
    }

    /// Veces que aparece, según lo que vale cada una.
    #[inline]
    pub fn times(&self) -> f32 {
        (self.count + TITLE_EXTRA * self.title) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_trip() {
        let all = [0, 1, 127, 128, 300, 70_000, u32::MAX];
        let mut bytes = Vec::new();
        all.iter().for_each(|n| write(&mut bytes, *n));
        let mut at = 0;
        assert_eq!(all.map(|_| read(&bytes, &mut at)), all);
        assert_eq!(at, bytes.len());
    }
}
