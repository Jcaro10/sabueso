//! El comando de terminal, ejecutado de verdad.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// Una carpeta nueva con notas, para una sola prueba.
fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in [
        ("Huerto.md", "Regar las plantas.\nComprar semillas y tierra."),
        ("casa/Obra.txt", "Pintar la cocina."),
        ("datos.csv", "semillas"),
        (".oculta/Secreto.md", "semillas"),
    ] {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn sabueso() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sabueso"))
}

fn stdout(out: &Output) -> &str {
    std::str::from_utf8(&out.stdout).unwrap()
}

#[test]
fn version() {
    for flag in ["-V", "--version"] {
        let out = sabueso().arg(flag).output().unwrap();
        assert!(out.status.success());
        assert_eq!(stdout(&out), format!("sabueso {}\n", env!("CARGO_PKG_VERSION")));
    }
}

#[test]
fn usage_without_a_folder() {
    let out = sabueso().output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty() && String::from_utf8_lossy(&out.stderr).contains("Uso:"));
}

#[test]
fn searches_md_and_txt_files() {
    let dir = folder("busca");
    let out = sabueso().arg(&dir).arg("semilla").output().unwrap();
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.starts_with("Huerto.md\n    Comprar semillas y tierra.\n1 resultado en "), "{text}");

    // Varias palabras sin comillas, y una carpeta dentro de otra.
    let out = sabueso().arg(&dir).args(["pintar", "cocina"]).output().unwrap();
    assert!(stdout(&out).starts_with("casa/Obra.txt\n"), "{}", stdout(&out));
}

#[test]
fn asks_for_queries() {
    let mut child = sabueso()
        .arg(folder("pregunta"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all("cocina\nxyzzy\n".as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("casa/Obra.txt") && text.contains("0 resultados"), "{text}");
}

#[test]
fn missing_folder_is_an_error() {
    let out = sabueso().arg(folder("falta").join("no-existe")).arg("casa").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty() && !out.stderr.is_empty());
}
