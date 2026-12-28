use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let fonts = manifest.join("../../assets/fonts");
    for (name, file) in [
        ("REGULAR", "regular.otf"),
        ("BOLD", "bold.otf"),
        ("ITALIC", "italic.otf"),
    ] {
        let path = fonts.join(file);
        println!("cargo:rerun-if-changed={}", relative(&manifest, &path));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let digest = format!("{:x}", Sha256::digest(&bytes));
        println!("cargo:rustc-env=RATTLE_FONT_SHA256_{name}={digest}");
    }
}

fn relative(manifest: &Path, path: &Path) -> String {
    path.strip_prefix(manifest)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}
