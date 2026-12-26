//! Compara sabueso con tantivy y con recorrer los textos uno a uno.
//!
//! ```sh
//! cargo run --release
//! ```
//!
//! Todo en memoria y en un hilo, con los mismos textos inventados (siempre los
//! mismos) y pidiendo los diez mejores resultados.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use tantivy::collector::{Count, TopDocs};
use tantivy::query::{BooleanQuery, FuzzyTermQuery, PhraseQuery, Query, TermQuery};
use tantivy::schema::{Field, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions};
use tantivy::tokenizer::{AsciiFoldingFilter, LowerCaser, SimpleTokenizer, TextAnalyzer};
use tantivy::{Term, doc};

/// Cuenta la memoria pedida y no devuelta.
struct Counting;
static USED: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        USED.fetch_add(l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        USED.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    /// Pocas palabras muy repetidas y muchas raras, como en un idioma real.
    fn zipf(&mut self, n: usize) -> usize {
        let u = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        ((n as f64).powf(u) - 1.0) as usize
    }
}

const VOCABULARY: usize = 30_000;
const WORDS_PER_DOC: usize = 250;

fn vocabulary() -> Vec<String> {
    let mut r = Random(7);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    while out.len() < VOCABULARY {
        let mut w = String::new();
        for _ in 0..2 + r.below(3) {
            w.push(['b', 'c', 'd', 'f', 'g', 'l', 'm', 'n', 'p', 'r', 's', 't', 'v'][r.below(13)]);
            w.push(['a', 'e', 'i', 'o', 'u', 'á', 'ó'][r.below(7)]);
        }
        if r.below(3) == 0 {
            w.push(['n', 'r', 's', 'l'][r.below(4)]);
        }
        if seen.insert(w.clone()) {
            out.push(w);
        }
    }
    out
}

fn fold(c: char) -> char {
    match c {
        'á' => 'a',
        'ó' => 'o',
        c => c.to_ascii_lowercase(),
    }
}
fn plain(w: &str) -> String {
    w.chars().map(fold).collect()
}

/// Como busca NotasRust 0.1: el texto literal, sin mayúsculas ni tildes.
fn contains(text: &str, needle: &[char]) -> bool {
    text.char_indices().any(|(i, c)| {
        fold(c) == needle[0] && {
            let mut rest = text[i..].chars();
            needle.iter().all(|n| rest.next().is_some_and(|c| fold(c) == *n))
        }
    })
}

/// Mediana y percentil 95, en microsegundos. Cada consulta se repite y vale la mejor.
fn time<Q>(queries: &[Q], repeat: usize, mut f: impl FnMut(&Q) -> usize) -> String {
    let mut all: Vec<f64> = queries
        .iter()
        .map(|q| {
            (0..repeat)
                .map(|_| {
                    let t = Instant::now();
                    black_box(f(q));
                    t.elapsed().as_secs_f64() * 1e6
                })
                .fold(f64::MAX, f64::min)
        })
        .collect();
    all.sort_by(f64::total_cmp);
    format!("{:.1} / {:.1} µs", all[all.len() / 2], all[all.len() * 95 / 100])
}

struct Tantivy {
    index: tantivy::Index,
    key: Field,
    body: Field,
}

fn build_tantivy(docs: &[String]) -> tantivy::Result<Tantivy> {
    let mut schema = Schema::builder();
    let key = schema.add_text_field("key", STRING | STORED);
    let indexing =
        TextFieldIndexing::default().set_tokenizer("es").set_index_option(IndexRecordOption::WithFreqsAndPositions);
    let body = schema.add_text_field("body", TextOptions::default().set_indexing_options(indexing));
    let index = tantivy::Index::create_in_ram(schema.build());
    let words = TextAnalyzer::builder(SimpleTokenizer::default()).filter(LowerCaser).filter(AsciiFoldingFilter).build();
    index.tokenizers().register("es", words);
    let mut writer = index.writer_with_num_threads(1, 100_000_000)?;
    for (i, d) in docs.iter().enumerate() {
        writer.add_document(doc!(key => i.to_string(), body => d.as_str()))?;
    }
    writer.commit()?;
    writer.wait_merging_threads()?;
    Ok(Tantivy { index, key, body })
}

fn main() -> tantivy::Result<()> {
    let vocabulary = vocabulary();
    for count in [2_000, 20_000] {
        let mut r = Random(99);
        let docs: Vec<String> = (0..count)
            .map(|_| {
                let words = (0..WORDS_PER_DOC).map(|_| vocabulary[r.zipf(VOCABULARY)].as_str());
                words.collect::<Vec<_>>().join(" ")
            })
            .collect();
        let bytes: usize = docs.iter().map(String::len).sum();
        println!("\n## {count} documentos ({:.1} MB de texto)\n", bytes as f64 / 1e6);

        let before = USED.load(Relaxed);
        let t = Instant::now();
        let mut ours = sabueso::Index::new();
        for (i, d) in docs.iter().enumerate() {
            ours.add(&i.to_string(), "", d);
        }
        ours.optimize();
        let (our_time, our_memory) = (t.elapsed(), USED.load(Relaxed) - before);

        let before = USED.load(Relaxed);
        let t = Instant::now();
        let theirs = build_tantivy(&docs)?;
        let reader = theirs.index.reader()?;
        let searcher = reader.searcher();
        let (their_time, their_memory) = (t.elapsed(), USED.load(Relaxed).saturating_sub(before));

        // Palabras frecuentes y raras por igual, presentes en los textos.
        let mut pick = || plain(docs[r.below(count)].split(' ').nth(r.below(WORDS_PER_DOC)).unwrap());
        let one: Vec<String> = (0..200).map(|_| pick()).collect();
        let two: Vec<(String, String)> = (0..200).map(|_| (pick(), pick())).collect();
        // Una letra cambiada por otra que el vocabulario no usa: nunca existe tal cual.
        let typo: Vec<String> = one
            .iter()
            .filter(|w| (4..=7).contains(&w.len()))
            .take(50)
            .map(|w| format!("{}k{}", &w[..2], &w[3..]))
            .collect();

        let term = |w: &str| Term::from_field_text(theirs.body, w);
        let ask = |q: &dyn Query| searcher.search(q, &(TopDocs::with_limit(10).order_by_score(), Count)).unwrap();
        let word = |w: &str| -> Box<dyn Query> { Box::new(TermQuery::new(term(w), IndexRecordOption::WithFreqs)) };
        let both = |(a, b): &(String, String)| BooleanQuery::intersection(vec![word(a), word(b)]);

        println!("| | sabueso | tantivy | recorrer los textos |\n|---|---:|---:|---:|");
        println!(
            "| Crear el índice | {:.0} ms | {:.0} ms | — |",
            our_time.as_secs_f64() * 1e3,
            their_time.as_secs_f64() * 1e3
        );
        println!(
            "| Memoria del índice | {:.1} MB | {:.1} MB | — |",
            our_memory as f64 / 1e6,
            their_memory as f64 / 1e6
        );
        let scan = |words: &[&str]| {
            let needles: Vec<Vec<char>> = words.iter().map(|w| w.chars().collect()).collect();
            docs.iter().filter(|d| needles.iter().all(|n| contains(d, n))).count()
        };
        let sample = 20;
        println!(
            "| Una palabra | {} | {} | {} |",
            time(&one, 5, |w| ours.search(&format!("{w} "), 10).total),
            time(&one, 5, |w| ask(&*word(w)).1),
            time(&one[..sample], 1, |w| scan(&[w]))
        );
        println!(
            "| Dos palabras | {} | {} | {} |",
            time(&two, 5, |(a, b)| ours.search(&format!("{a} {b} "), 10).total),
            time(&two, 5, |q| ask(&both(q)).1),
            time(&two[..sample], 1, |(a, b)| scan(&[a, b]))
        );
        // Dos palabras seguidas de algún texto.
        let phrases: Vec<(String, String)> = (0..200)
            .map(|_| {
                let mut words = docs[r.below(count)].split(' ').skip(r.below(WORDS_PER_DOC - 1)).map(plain);
                (words.next().unwrap(), words.next().unwrap())
            })
            .collect();
        println!(
            "| Frase de dos palabras | {} | {} | — |",
            time(&phrases, 5, |(a, b)| ours.search(&format!("\"{a} {b}\""), 10).total),
            time(&phrases, 5, |(a, b)| ask(&PhraseQuery::new(vec![term(a), term(b)])).1)
        );
        println!(
            "| Una palabra con errata | {} | {} | — |",
            time(&typo, 5, |w| ours.search(&format!("{w} "), 10).total),
            time(&typo, 5, |w| ask(&FuzzyTermQuery::new(term(w), 1, true)).1)
        );

        // Los dos deben encontrar lo mismo. sabueso además acepta singular y
        // plural, así que las palabras sueltas se comparan entre comillas.
        let mut same_best = 0;
        for w in &one {
            let r = ours.search(&format!("\"{w}\""), 10);
            let (top, total) = ask(&*word(w));
            assert_eq!(r.total, total, "{w}");
            let first: tantivy::TantivyDocument = searcher.doc(top[0].1)?;
            use tantivy::schema::Value;
            same_best += (first.get_first(theirs.key).and_then(|v| v.as_str()) == Some(r.hits[0].key)) as usize;
        }
        for (a, b) in &phrases {
            let (_, total) = ask(&PhraseQuery::new(vec![term(a), term(b)]));
            assert_eq!(ours.search(&format!("\"{a} {b}\""), 10).total, total, "{a} {b}");
        }
        // Cambiar un documento y encontrar ya el texto nuevo.
        let changed: Vec<usize> = (0..30).map(|_| r.below(count)).collect();
        let ours_edit = time(&changed, 1, |i| {
            ours.add(&i.to_string(), "", &format!("{} kiwikiwi", docs[*i]));
            ours.search("kiwikiwi ", 10).total
        });
        let mut writer: tantivy::IndexWriter = theirs.index.writer_with_num_threads(1, 100_000_000)?;
        let theirs_edit = time(&changed, 1, |i| {
            writer.delete_term(Term::from_field_text(theirs.key, &i.to_string()));
            let body = format!("{} kiwikiwi", docs[*i]);
            writer.add_document(doc!(theirs.key => i.to_string(), theirs.body => body)).unwrap();
            writer.commit().unwrap();
            reader.reload().unwrap();
            reader.searcher().search(&*word("kiwikiwi"), &Count).unwrap()
        });
        println!("| Cambiar un documento y encontrarlo | {ours_edit} | {theirs_edit} | — |");
        // Lo que hace sabueso por su cuenta cada cierto número de cambios.
        println!(
            "\nPausa al compactar sabueso: {}.",
            time(&[()], 1, |_| {
                ours.optimize();
                ours.len()
            })
        );
        println!("\nMismo número de resultados en las {} palabras; mismo primer resultado en {same_best}.", one.len());
    }
    Ok(())
}
