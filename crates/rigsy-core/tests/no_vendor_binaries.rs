use std::{fs, path::Path};

const ALLOWED_PICTURES: &[&str] = &["docs/screenshot.png", "packaging/windows/rigsy.ico"];
const PICTURE_EXTENSIONS: &[&str] = &[
    "ani", "apng", "avif", "bmp", "cur", "dds", "dib", "exr", "gif", "hdr", "heic", "heif", "icns",
    "ico", "jfif", "jp2", "jpe", "jpeg", "jpg", "jxl", "pbm", "pcx", "pgm", "png", "pnm", "ppm",
    "psd", "qoi", "svg", "svgz", "tga", "tif", "tiff", "webp", "xbm", "xpm",
];

fn allowed_picture(relative: &Path) -> bool {
    let extension = relative
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    !PICTURE_EXTENSIONS.contains(&extension.as_str())
        || ALLOWED_PICTURES.iter().any(|p| relative == Path::new(p))
}

#[test]
fn worktree_has_no_vendor_binaries() {
    fn scan(root: &Path, dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if entry.file_type().unwrap().is_dir() {
                if name != ".git" && name != "target" {
                    scan(root, &entry.path());
                }
            } else {
                assert!(
                    !name.ends_with(".sys")
                        && !["ngenuity", "sonami", "airoha", "vachpxkd"]
                            .iter()
                            .any(|p| name.starts_with(p)),
                    "Vendor file in worktree: {}",
                    entry.path().display()
                );
                assert!(
                    allowed_picture(entry.path().strip_prefix(root).unwrap()),
                    "Picture file outside the allow list: {}",
                    entry.path().display()
                );
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    scan(&root, &root);
}

#[test]
fn picture_allow_list_uses_path_and_case_insensitive_extensions() {
    assert!(allowed_picture(Path::new("docs/screenshot.png")));
    assert!(!allowed_picture(Path::new("other/screenshot.png")));
    assert!(!allowed_picture(Path::new("headset.PNG")));
    assert!(!allowed_picture(Path::new("headset.WebP")));
}
