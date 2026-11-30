//! Where the test series of the repository lies. Only for tests.

use std::path::PathBuf;

/// Folder of the test series (`testdaten/reich`), canonicalized.
///
/// Only for tests: the path points into the checkout the crate was built from. The
/// files are not under the license of the repository, see `RECHTE.md` in the folder.
///
/// # Panics
///
/// If the folder is missing.
#[must_use]
pub fn reihe_pfad() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/reich");
    path.canonicalize()
        .unwrap_or_else(|e| panic!("Testreihe fehlt: {}: {e}", path.display()))
}
