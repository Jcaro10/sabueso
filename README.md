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

Todavía no está en crates.io. Se añade desde GitHub:

```sh
cargo add --git https://github.com/Jcaro10/sabueso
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
cargo run --release -- <carpeta> "huerto -riego"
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

Con textos inventados de 250 palabras, todo en memoria, en un hilo y pidiendo los diez mejores resultados. Los tiempos de búsqueda son mediana / percentil 95. «Recorrer los textos» es buscar el texto literal nota por nota, sin índice.

**2.000 documentos (4,1 MB de texto)**

| | sabueso | tantivy 0.27 | recorrer los textos |
|---|---:|---:|---:|
| Crear el índice | 108 ms | 108 ms | — |
| Memoria del índice | 1,9 MB | 1,6 MB | — |
| Una palabra | 4,8 / 10,5 µs | 3,6 / 7,8 µs | 9.436,0 / 12.013,6 µs |
| Dos palabras | 5,3 / 32,0 µs | 5,7 / 102,6 µs | 11.047,0 / 14.177,1 µs |
| Frase de dos palabras | 6,0 / 115,4 µs | 6,3 / 169,6 µs | — |
| Una palabra con errata | 46,5 / 64,5 µs | 22,4 / 28,9 µs | — |
| Cambiar un documento y encontrarlo | 54,6 / 91,5 µs | 5.616,6 / 109.094,9 µs | — |

**20.000 documentos (41,1 MB de texto)**

| | sabueso | tantivy 0.27 | recorrer los textos |
|---|---:|---:|---:|
| Crear el índice | 914 ms | 920 ms | — |
| Memoria del índice | 15,1 MB | 11,9 MB | — |
| Una palabra | 17,5 / 47,4 µs | 13,3 / 50,7 µs | 91.439,7 / 124.321,0 µs |
| Dos palabras | 38,0 / 304,3 µs | 23,9 / 1.324,9 µs | 115.819,5 / 152.742,4 µs |
| Frase de dos palabras | 32,8 / 1.274,5 µs | 12,4 / 1.802,6 µs | — |
| Una palabra con errata | 107,8 / 298,8 µs | 56,8 / 105,6 µs | — |
| Cambiar un documento y encontrarlo | 58,2 / 91,5 µs | 5.309,9 / 105.862,3 µs | — |

Cómo leerlo:

- **sabueso gana al actualizar.** Es para lo que está pensado: una nota cambia y se encuentra al instante. tantivy prepara los cambios por lotes, así que confirmar uno solo es su peor caso. A cambio, sabueso se compacta cada cierto número de cambios, con una pausa de unos 9 ms con 2.000 documentos y 67 ms con 20.000.
- **Con miles de documentos van parejos** en dos palabras y frases.
- **[tantivy](https://github.com/quickwit-oss/tantivy) gana** en memoria, en palabras sueltas y con erratas, y su ventaja crece con el tamaño. Para colecciones grandes o que no caben en memoria, es la mejor opción.

En las 200 palabras y 200 frases probadas con cada tamaño, los dos encuentran el mismo número de documentos, y con las palabras ponen el mismo en primer lugar.

Se repite con `cargo run --release` dentro de `comparativa/`.

## Límites

- El índice vive en memoria: no se guarda en disco.
- Una consulta solo con exclusiones (`-riego`) no encuentra nada.
- Solo relaciona singular y plural; no conjuga verbos ni busca sinónimos.

## Licencia

MIT. Consulta el archivo `LICENSE`.
