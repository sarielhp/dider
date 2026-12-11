#[path = "dblp_local_db.rs"]
mod db;

#[path = "dblp_local_xml.rs"]
mod xml;

#[path = "dblp_local_query.rs"]
mod query;

#[path = "dblp_local_install.rs"]
mod install;

pub use db::{
    DblpStatus, dblp_db_path, dblp_remove, dblp_remove_at, dblp_status, dblp_status_at,
    open_or_create_db,
};
pub use install::{download_dblp_dump, handle_cli_action, install_dblp};
pub use query::{query_local_dblp, tokenize_fts_query};
pub use xml::{decode_xml_entities, index_from_file, index_xml_stream};

pub(crate) use db::{DBLP_CONN_CACHE, DblpRow, commit_batch};
#[cfg(test)]
pub(crate) use install::download_and_index;

#[cfg(test)]
#[path = "dblp_local_tests.rs"]
mod tests;
