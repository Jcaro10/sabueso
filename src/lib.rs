//! Buscador de texto en memoria pensado para el español, sin dependencias.
//!
//! ```
//! let mut index = sabueso::Index::new();
//! index.add("huerto.md", "Huerto en casa", "Regar las plantas y preparar los semilleros.");
//! index.add("viaje.md", "Viaje a la costa", "Lista de equipaje y canciones para el camino.");
//!
//! // Plural por singular y sin tilde.
//! assert_eq!(index.search("cancion", 10).hits[0].key, "viaje.md");
//! // Con una errata.
//! assert_eq!(index.search("semileros", 10).hits[0].key, "huerto.md");
//! ```

#![warn(missing_docs)]

mod fuzzy;
mod index;
mod postings;
mod query;
mod ranking;
mod segment;
mod text;

pub use index::{Hit, Index, Results};
pub use text::marks;
