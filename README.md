# sabueso

[![CI](https://github.com/Jcaro10/sabueso/actions/workflows/ci.yml/badge.svg)](https://github.com/Jcaro10/sabueso/actions/workflows/ci.yml)
![Licencia: MIT](https://img.shields.io/badge/licencia-MIT-blue.svg)

Buscador de texto en memoria pensado para el español, escrito en Rust y **sin dependencias**. Sirve como librería y como comando de terminal.

- **Ordena por relevancia** con BM25; el título pesa más que el texto.
- **Singular y plural:** `luz` encuentra «luces» y `canciones`, «canción», sin confundir «caso» con «casa».
- **Tildes y eñe:** `cancion` encuentra «canción», pero «ano» no es «año».
- **Erratas:** si una palabra no existe, busca las parecidas. `semila` encuentra «semillas».
- **Frases y exclusiones:** `"huerto en casa" -riego`.
- **Mientras escribes:** la última palabra se completa sola.
- **Se actualiza al momento:** añadir, cambiar o quitar un documento no obliga a rehacer el índice. Tras una carga grande, `index.optimize()` lo compacta.

## Usar como librería

```sh
cargo add sabueso
```

```rust
let mut index = sabueso::Index::new();
index.add("huerto.md", "Huerto en casa", "Regar las plantas y preparar los semilleros.");

let results = index.search("semileros", 10);
assert_eq!(results.hits[0].key, "huerto.md");
```

`sabueso::marks(texto, &results.terms)` devuelve los lugares que hay que resaltar.

## Usar en la terminal

Busca en los `.md` y `.txt` de una carpeta. Sin consulta, las va pidiendo.

```sh
cargo install sabueso
sabueso <carpeta> "huerto -riego"
```

## Cómo funciona

| Archivo | Contenido |
|---|---|
| `src/text.rs` | Separa las palabras, quita las tildes y propone singulares y plurales |
| `src/query.rs` | Interpreta lo que se escribe |
| `src/segment.rs` | Dónde vive el índice: una parte ampliable con lo recién añadido y otra compacta, que se juntan cada cierto tiempo |
| `src/postings.rs` | En qué documentos y lugares está cada palabra, con números de longitud variable y bloques que se pueden saltar |
| `src/fuzzy.rs` | Distancia de edición sobre el diccionario ordenado: si un principio ya no sirve, salta todas las palabras que empiezan así |
| `src/ranking.rs` | BM25 y selección de los mejores, sin mirar los bloques que no pueden mejorarlos |
| `src/index.rs` | Une todo: añadir, quitar y buscar |

No recorta las palabras a una raíz, como es habitual: genera los posibles singulares y plurales y usa solo los que existen en el índice.

Las pruebas comparan los resultados con leer los textos uno a uno, tras miles de cambios al azar.

## Comparación

Con textos inventados de 250 palabras, todo en memoria, en un hilo y pidiendo los diez mejores resultados. Los tiempos de búsqueda son mediana / percentil 95, y cada cifra es la mediana de tres ejecuciones (27-12-2026, Windows 11). «Recorrer los textos» es buscar el texto literal nota por nota, sin índice.

**2.000 documentos (4,1 MB de texto)**

| | sabueso | tantivy 0.27 | recorrer los textos |
|---|---:|---:|---:|
| Crear el índice | 100 ms | 119 ms | — |
| Memoria del índice | 1,9 MB | 1,6 MB | — |
| Una palabra | 3,9 / 10,3 µs | 2,8 / 7,2 µs | 9.304,0 / 10.901,4 µs |
| Dos palabras | 4,2 / 29,5 µs | 4,6 / 101,3 µs | 10.780,6 / 14.631,4 µs |
| Frase de dos palabras | 4,5 / 111,4 µs | 5,2 / 168,3 µs | — |
| Una palabra con errata | 43,9 / 62,7 µs | 21,9 / 28,4 µs | — |
| Cambiar un documento y encontrarlo | 59,7 / 111,4 µs | 6.345,4 / 106.641,8 µs | — |

**20.000 documentos (41,1 MB de texto)**

| | sabueso | tantivy 0.27 | recorrer los textos |
|---|---:|---:|---:|
| Crear el índice | 977 ms | 954 ms | — |
| Memoria del índice | 15,1 MB | 11,9 MB | — |
| Una palabra | 17,8 / 46,2 µs | 12,4 / 47,8 µs | 89.058,3 / 111.661,3 µs |
| Dos palabras | 34,6 / 296,3 µs | 22,5 / 1.327,6 µs | 110.521,0 / 137.769,2 µs |
| Frase de dos palabras | 29,1 / 1.334,9 µs | 12,7 / 1.833,1 µs | — |
| Una palabra con errata | 110,1 / 286,3 µs | 66,0 / 128,0 µs | — |
| Cambiar un documento y encontrarlo | 62,5 / 147,6 µs | 6.455,5 / 106.751,9 µs | — |

Cómo leerlo:

- **sabueso gana al actualizar.** Es para lo que está pensado: una nota cambia y se encuentra al instante. tantivy prepara los cambios por lotes, así que confirmar uno solo es su peor caso. A cambio, sabueso se compacta cada cierto número de cambios, con una pausa de unos 10 ms con 2.000 documentos y de 75 a 140 ms con 20.000.
- **Con 2.000 documentos van parejos** en dos palabras y frases.
- **[tantivy](https://github.com/quickwit-oss/tantivy) gana** en memoria, en palabras sueltas y con erratas, y su ventaja crece con el tamaño. Para colecciones grandes o que no caben en memoria, es la mejor opción.

En las 200 palabras y 200 frases probadas con cada tamaño, los dos encuentran el mismo número de documentos, y con las palabras ponen el mismo en primer lugar.

Se repite con `cargo run --release` dentro de `comparativa/`.

## Límites

- El índice vive en memoria: no se guarda en disco.
- Una consulta solo con exclusiones (`-riego`) no encuentra nada.
- Solo relaciona singular y plural; no conjuga verbos ni busca sinónimos.

## Versiones

Los cambios de cada versión están en [CHANGELOG.md](https://github.com/Jcaro10/sabueso/blob/main/CHANGELOG.md). Desde la 1.0 se sigue el [versionado semántico](https://semver.org/lang/es/).

## Licencia

MIT. Consulta el archivo `LICENSE`.
