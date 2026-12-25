pub(crate) mod assets;
pub(crate) mod icons;
pub(crate) mod notices;
pub(crate) mod run;
pub(crate) mod sponsors;

use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().expect("xtask has a parent").to_path_buf()
}
