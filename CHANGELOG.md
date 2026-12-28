# Cambios

## 1.0.0

Primera versión estable.

- Índice en memoria que se actualiza al añadir, cambiar o quitar documentos (`Index`).
- Resultados ordenados con BM25; el título pesa más que el texto.
- Singular y plural, tildes, erratas, frases exactas, exclusiones y última palabra a medio escribir.
- `Results::corrected` avisa si se han buscado palabras parecidas por una errata.
- `marks` devuelve los lugares del texto que hay que resaltar.
- Comando `sabueso` para buscar en los `.md` y `.txt` de una carpeta.
- Sin dependencias. Requiere Rust 1.88 o posterior.
