use sabueso::{Index, marks};

fn keys(index: &Index, query: &str) -> Vec<String> {
    index.search(query, 100).hits.iter().map(|h| h.key.to_string()).collect()
}

fn sorted(index: &Index, query: &str) -> Vec<String> {
    let mut k = keys(index, query);
    k.sort();
    k
}

fn notes() -> Index {
    let mut i = Index::new();
    i.add("huerto", "Huerto en casa", "Regar las plantas por la mañana. Comprar semillas y tierra.");
    i.add("compost", "Compost", "Restos de cocina para el huerto. La tierra mejora en dos meses.");
    i.add("viaje", "Viaje a la costa", "Canciones para el camino y luces para la bici.");
    i.add("rust", "Aprender Rust", "La casa de los préstamos: un país con muchas reglas.");
    i
}

#[test]
fn title_goes_first() {
    assert_eq!(keys(&notes(), "huerto"), ["huerto", "compost"]);
}

#[test]
fn accents_and_number() {
    let i = notes();
    assert_eq!(keys(&i, "PRESTAMO"), ["rust"]);
    assert_eq!(keys(&i, "canción "), ["viaje"]);
    assert_eq!(keys(&i, "luz "), ["viaje"]);
    assert_eq!(keys(&i, "paises "), ["rust"]);
    assert_eq!(keys(&i, "mes "), ["compost"]);
    assert!(keys(&i, "manana ").len() == 1, "la ñ solo se perdona como errata");
}

#[test]
fn all_words_phrases_and_exclusions() {
    let i = notes();
    assert_eq!(sorted(&i, "casa"), ["huerto", "rust"]);
    assert_eq!(sorted(&i, "tierra huerto "), ["compost", "huerto"]);
    assert_eq!(keys(&i, "tierra -regar"), ["compost"]);
    assert_eq!(keys(&i, "\"en casa\""), ["huerto"]);
    assert!(keys(&i, "\"casa en\"").is_empty());
    assert!(keys(&i, "\"casa regar\"").is_empty(), "el título y el texto no forman frase");
    assert!(keys(&i, "").is_empty() && keys(&i, "-casa").is_empty());
}

#[test]
fn unfinished_words_and_typos() {
    let i = notes();
    assert_eq!(keys(&i, "sem"), ["huerto"]);
    assert!(keys(&i, "sem ").is_empty());
    assert_eq!(keys(&i, "caminno"), ["viaje"]);
    assert_eq!(keys(&i, "smeillas"), ["huerto"]);
    assert_eq!(keys(&i, "semila "), ["huerto"], "errata y plural a la vez");
    assert!(keys(&i, "xyzzy").is_empty());
    for (query, corrected) in
        [("sem", false), ("semilla ", false), ("semila ", true), ("tierra semila", true), ("xyzzy", false)]
    {
        assert_eq!(i.search(query, 10).corrected, corrected, "{query}");
    }
}

#[test]
fn terms_are_the_words_to_highlight() {
    let i = notes();
    let text = "Canciones para el camino";
    let r = i.search("cancion", 10);
    let found: Vec<&str> = marks(text, &r.terms).into_iter().map(|m| &text[m]).collect();
    assert_eq!(found, ["Canciones"]);
}

#[test]
fn limit_keeps_the_best_and_the_total() {
    let mut i = Index::new();
    for n in 0..50 {
        i.add(&n.to_string(), "", &format!("{}{}", "gato ".repeat(n + 1), "perro ".repeat(50 - n)));
    }
    let all = keys(&i, "gato ");
    let r = i.search("gato ", 5);
    assert_eq!(r.total, 50);
    assert_eq!(r.hits.iter().map(|h| h.key).collect::<Vec<_>>(), all[..5]);
    assert_eq!(all[0], "49");
    assert!(i.search("gato ", 0).hits.is_empty());
}

#[test]
fn empty_index() {
    let mut i = Index::new();
    assert!(i.is_empty() && !i.remove("nada"));
    i.optimize();
    for query in ["", "casa", "\"en casa\"", "-casa", "casa -perro"] {
        let r = i.search(query, 10);
        assert!(r.hits.is_empty() && r.terms.is_empty() && r.total == 0 && !r.corrected, "{query}");
    }
    // Vacío otra vez después de usarlo, y con un documento sin palabras.
    i.add("a", "Casa", "");
    assert!(i.remove("a") && i.is_empty() && keys(&i, "casa").is_empty());
    i.add("b", "", "");
    assert_eq!((i.len(), i.search("casa", 10).total), (1, 0));
}

#[test]
fn limit_zero_still_counts() {
    let i = notes();
    for query in ["casa ", "tierra huerto ", "\"en casa\"", "cas"] {
        let r = i.search(query, 0);
        assert!(r.hits.is_empty(), "{query}");
        assert_eq!(r.total, i.search(query, usize::MAX).hits.len(), "{query}");
        assert!(r.total > 0, "{query}");
    }
}

#[test]
fn only_exclusions_find_nothing() {
    let r = notes();
    for query in ["-riego", "-casa -huerto", "-\"en casa\""] {
        assert_eq!(r.search(query, 10).total, 0, "{query}");
    }
}

#[test]
fn odd_queries() {
    let i = notes();
    for query in [" ", "-", "--", "\"", "\"\"", "-\"", "🌱", "-🌱", "¿?", "\0", "\u{301}", "\t\n"] {
        assert_eq!(i.search(query, 10).total, 0, "{query:?}");
    }
    assert_eq!(keys(&i, "🌱 compost 🌱"), ["compost"]);
    assert_eq!(keys(&i, "¿compost?"), ["compost"]);
    assert_eq!(keys(&i, "\"en casa"), ["huerto"], "comillas sin cerrar");
    assert!(keys(&i, &"ñ".repeat(10_000)).is_empty());
    assert_eq!(keys(&i, &"compost ".repeat(1_000)), ["compost"]);
}

#[test]
fn emojis_and_other_alphabets() {
    let mut i = Index::new();
    let text = "🌱Semillas👩‍🌾 de tomate🍅, Москва y 東京";
    i.add("a", "🌱", text);
    for (query, word) in [("semillas ", "Semillas"), ("tomate ", "tomate"), ("МОСКВА ", "Москва"), ("東京 ", "東京")]
    {
        let r = i.search(query, 10);
        assert_eq!(r.total, 1, "{query}");
        let found: Vec<&str> = marks(text, &r.terms).into_iter().map(|m| &text[m]).collect();
        assert_eq!(found, [word]);
    }
}

/// Generador sencillo y repetible (xorshift).
struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Añade, cambia y quita al azar, y compara con mirar los textos uno a uno y
/// con un índice hecho de cero.
#[test]
fn same_as_reading_every_document() {
    const WORDS: [&str; 8] = ["qa", "wo", "er", "ti", "yu", "op", "la", "du"];
    let mut random = Random(42);
    let mut index = Index::new();
    let mut texts = std::collections::BTreeMap::<String, String>::new();
    for step in 0..3000 {
        let key = random.below(60).to_string();
        if random.below(3) == 0 {
            assert_eq!(index.remove(&key), texts.remove(&key).is_some());
        } else {
            let n = random.below(7);
            let text = (0..n).map(|_| WORDS[random.below(8)]).collect::<Vec<_>>().join(" ");
            index.add(&key, "", &text);
            texts.insert(key, text);
        }
        assert_eq!(index.len(), texts.len());
        if step % 5 != 0 {
            continue;
        }
        let (a, b, c) = (WORDS[random.below(8)], WORDS[random.below(8)], WORDS[random.below(8)]);
        let has = |text: &str, w: &str| text.split(' ').any(|x| x == w);
        let expect = |f: &dyn Fn(&str) -> bool| -> Vec<String> {
            texts.iter().filter(|(_, t)| f(t)).map(|(k, _)| k.clone()).collect()
        };
        assert_eq!(sorted(&index, &format!("{a} {b} -{c}")), expect(&|t| has(t, a) && has(t, b) && !has(t, c)));
        let phrase = format!("{a} {b} {c}");
        assert_eq!(sorted(&index, &format!("\"{phrase}\"")), expect(&|t| t.contains(&phrase)));

        // Los borrados cuentan un poco en la puntuación hasta que se compacta.
        if step % 50 != 0 {
            continue;
        }
        index.optimize();
        let mut fresh = Index::new();
        texts.iter().for_each(|(k, t)| fresh.add(k, "", t));
        let scores = |i: &Index| {
            let mut s: Vec<_> =
                i.search(&format!("{a} "), 100).hits.iter().map(|h| (h.key.to_string(), h.score)).collect();
            s.sort_by(|x, y| x.0.cmp(&y.0));
            s
        };
        assert_eq!(scores(&index), scores(&fresh));
    }
}

/// Con listas largas entran en juego los bloques y los saltos. Se compara con
/// contar a mano, con el índice sin juntar, juntado y a medias.
#[test]
fn long_lists_and_blocks() {
    let mut random = Random(5);
    let docs: Vec<Vec<usize>> = (0..3000)
        .map(|_| {
            // Unas palabras están en casi todos los documentos y otras en muy pocos.
            let n = 5 + random.below(40);
            let mut word = || {
                let m = [2, 10, 100, 1000][random.below(4)];
                m + random.below(m)
            };
            (0..n).map(|_| word()).collect()
        })
        .collect();
    let text = |d: &Vec<usize>| d.iter().map(|w| format!("w{w}x")).collect::<Vec<_>>().join(" ");
    let mut index = Index::new();
    let check = |index: &Index, count: usize, alive: &dyn Fn(usize) -> bool, random: &mut Random| {
        for _ in 0..60 {
            let from = &docs[random.below(count)];
            let at = random.below(from.len() - 1);
            let (a, b) = (from[at], from[at + 1]);
            let expect = |f: &dyn Fn(&Vec<usize>) -> bool| -> Vec<String> {
                let mut k: Vec<_> = (0..count).filter(|i| alive(*i) && f(&docs[*i])).map(|i| i.to_string()).collect();
                k.sort();
                k
            };
            let all = |q: &str| {
                let r = index.search(q, 5000);
                assert_eq!(r.total, r.hits.len());
                let few = index.search(q, 7);
                assert_eq!(few.total, r.total, "{q}");
                assert_eq!(few.hits, r.hits[..r.hits.len().min(7)], "saltar bloques no cambia los mejores: {q}");
                let mut k: Vec<_> = r.hits.iter().map(|h| h.key.to_string()).collect();
                k.sort();
                k
            };
            assert_eq!(all(&format!("w{a}x ")), expect(&|d| d.contains(&a)));
            assert_eq!(all(&format!("w{a}x w{b}x ")), expect(&|d| d.contains(&a) && d.contains(&b)));
            assert_eq!(all(&format!("w{a}x -w{b}x ")), expect(&|d| d.contains(&a) && !d.contains(&b)));
            assert_eq!(all(&format!("\"w{a}x w{b}x\"")), expect(&|d| d.windows(2).any(|p| p == [a, b])));
        }
    };
    for (i, d) in docs.iter().enumerate() {
        index.add(&i.to_string(), "", &text(d));
        if i == 1499 {
            check(&index, 1500, &|_| true, &mut random);
            index.optimize();
            check(&index, 1500, &|_| true, &mut random);
        }
    }
    check(&index, 3000, &|_| true, &mut random);
    for i in (0..3000).step_by(9) {
        assert!(index.remove(&i.to_string()));
    }
    check(&index, 3000, &|i| i % 9 != 0, &mut random);
    index.optimize();
    check(&index, 3000, &|i| i % 9 != 0, &mut random);
}
