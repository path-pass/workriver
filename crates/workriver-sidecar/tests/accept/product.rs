//! Each stage uses the product beside the rig, from the same build.
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub fn check(bin: &Path, path: &Path, commit: &str) -> Result<String, &'static str> {
    if path != bin.join("workriver") || !path.is_absolute() || path.is_symlink() {
        return Err("unexpected product path");
    }
    if fs::read_to_string(bin.join("commit")).map_err(|_| "missing commit")?.trim() != commit {
        return Err("product and rig commits differ");
    }
    let bytes = fs::read(path).map_err(|_| "missing product")?;
    let digest: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if fs::read_to_string(bin.join("workriver.sha256")).map_err(|_| "missing digest")?.trim() != format!("{digest}  workriver") {
        return Err("product digest differs");
    }
    Ok(digest)
}
