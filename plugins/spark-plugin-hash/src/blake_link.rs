//! Links the BLAKE2b-256 hasher without spelling its exported name.

pub use linked::Hasher;

#[allow(non_snake_case)]
mod linked {
    include!(concat!(env!("OUT_DIR"), "/blake_link.rs"));
}
