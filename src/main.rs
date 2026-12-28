//! `sabueso <carpeta> [consulta]`: busca en los `.md` y `.txt` de una carpeta.

use std::collections::HashMap;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use sabueso::{Index, Results, marks};

const SHOWN: usize = 10;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next().filter(|a| a != "-h" && a != "--help") else {
        eprintln!("Uso: sabueso <carpeta> [consulta]\n\nSin consulta, las va pidiendo. Ejemplos:");
        eprintln!("  huerto casa    las dos palabras\n  \"en casa\"      la frase\n  huerto -riego  sin «riego»");
        return ExitCode::from(2);
    };
    if folder == "-V" || folder == "--version" {
        println!("sabueso {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let query = args.collect::<Vec<_>>().join(" ");
    match run(Path::new(&folder), &query) {
        Ok(()) => ExitCode::SUCCESS,
        // Al cortar la salida (`sabueso … | head`) no hay nada que avisar.
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{folder}: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(folder: &Path, query: &str) -> io::Result<()> {
    let mut files = Vec::new();
    collect(folder, &mut files)?;
    let mut texts = HashMap::new();
    for path in files {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let key = path.strip_prefix(folder).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                texts.insert(key, String::from_utf8_lossy(&bytes).into_owned());
            }
            Err(e) => eprintln!("{}: {e}", path.display()),
        }
    }
    let start = Instant::now();
    let mut index = Index::new();
    for (key, text) in &texts {
        let title = Path::new(key).file_stem().unwrap_or_default().to_string_lossy();
        index.add(key, &title, text);
    }
    index.optimize();
    eprintln!("{} documentos en {:.1} ms", index.len(), start.elapsed().as_secs_f64() * 1e3);

    let mut out = io::stdout().lock();
    if !query.is_empty() {
        return show(&mut out, &index, &texts, query);
    }
    let mut lines = io::stdin().lock().lines();
    loop {
        eprint!("> ");
        let Some(line) = lines.next().transpose()? else { return Ok(()) };
        show(&mut out, &index, &texts, &line)?;
    }
}

/// Archivos de texto de la carpeta, sin entrar en las ocultas ni en enlaces.
fn collect(folder: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let (path, kind) = (entry.path(), entry.file_type()?);
        if kind.is_dir() {
            if let Err(e) = collect(&path, out) {
                eprintln!("{}: {e}", path.display());
            }
        } else if kind.is_file() && path.extension().is_some_and(|x| x == "md" || x == "txt") {
            out.push(path);
        }
    }
    Ok(())
}

fn show(out: &mut impl Write, index: &Index, texts: &HashMap<String, String>, query: &str) -> io::Result<()> {
    let start = Instant::now();
    let results = index.search(query, SHOWN);
    let took = start.elapsed();
    let color = io::stdout().is_terminal();
    for hit in &results.hits {
        writeln!(out, "{}", paint(hit.key, &results, color))?;
        // La línea con más palabras distintas de las buscadas.
        let count =
            |line: &&str| results.terms.iter().filter(|t| !marks(line, std::slice::from_ref(t)).is_empty()).count();
        let best = texts[hit.key].lines().rev().max_by_key(count).filter(|l| count(l) > 0);
        if let Some(line) = best {
            writeln!(out, "    {}", paint(line.trim(), &results, color))?;
        }
    }
    let noun = if results.total == 1 { "resultado" } else { "resultados" };
    writeln!(out, "{} {noun} en {:.3} ms\n", results.total, took.as_secs_f64() * 1e3)
}

/// Resalta en negrita lo encontrado.
fn paint(text: &str, results: &Results, color: bool) -> String {
    if !color {
        return text.to_string();
    }
    let mut out = String::new();
    let mut from = 0;
    for m in marks(text, &results.terms) {
        out += &text[from..m.start];
        out += &format!("\x1b[1;35m{}\x1b[0m", &text[m.clone()]);
        from = m.end;
    }
    out + &text[from..]
}
