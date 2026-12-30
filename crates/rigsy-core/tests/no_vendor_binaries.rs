use std::{fs, path::Path};

#[test]
fn worktree_has_no_vendor_binaries() {
    fn scan(dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if entry.file_type().unwrap().is_dir() {
                if name != ".git" && name != "target" {
                    scan(&entry.path());
                }
            } else {
                assert!(
                    !name.ends_with(".sys")
                        && !["ngenuity", "sonami", "airoha", "vachpxkd"].iter().any(|p| name.starts_with(p)),
                    "Vendor file in worktree: {}",
                    entry.path().display()
                );
            }
        }
    }
    scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
}
