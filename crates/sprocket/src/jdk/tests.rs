use std::io::Write;
use std::path::Path;

use tempfile::TempDir;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use super::archive::{extract, locate_jdk_root};
use super::store::normalized_version;

fn temp_dir() -> TempDir {
    tempfile::tempdir().unwrap()
}

fn create_fake_jdk(root: &Path) {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let suffix = std::env::consts::EXE_SUFFIX;
    std::fs::write(bin.join(format!("java{suffix}")), b"java").unwrap();
    std::fs::write(bin.join(format!("javac{suffix}")), b"javac").unwrap();
}

#[test]
fn normalizes_version_specs() {
    assert_eq!(normalized_version("21").unwrap(), "21");
    assert_eq!(normalized_version(" 17 ").unwrap(), "17");
    assert_eq!(normalized_version("temurin-21").unwrap(), "21");
    assert_eq!(normalized_version("temurin@17").unwrap(), "17");
    assert_eq!(normalized_version("1.8").unwrap(), "8");
    assert!(normalized_version("latest").is_err());
    assert!(normalized_version("0").is_err());
}

#[test]
fn extracts_tar_gz_and_locates_jdk_root() {
    let temp = temp_dir();
    let source = temp.path().join("source").join("jdk-21");
    create_fake_jdk(&source);
    let archive_path = temp.path().join("jdk.tar.gz");
    let file = std::fs::File::create(&archive_path).unwrap();
    let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut builder = tar::Builder::new(encoder);
    builder.append_dir_all("jdk-21", &source).unwrap();
    let encoder = builder.into_inner().unwrap();
    encoder.finish().unwrap();

    let destination = temp.path().join("extracted");
    std::fs::create_dir_all(&destination).unwrap();
    extract(&archive_path, &destination).unwrap();
    let root = locate_jdk_root(&destination).unwrap();
    assert_eq!(
        root.file_name().and_then(|name| name.to_str()),
        Some("jdk-21")
    );
    assert!(
        root.join("bin")
            .join(format!("javac{}", std::env::consts::EXE_SUFFIX))
            .is_file()
    );
}

#[test]
fn extracts_zip_and_locates_nested_macos_home() {
    let temp = temp_dir();
    let archive_path = temp.path().join("jdk.zip");
    let file = std::fs::File::create(&archive_path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let suffix = std::env::consts::EXE_SUFFIX;
    for tool in ["java", "javac"] {
        zip.start_file(
            format!("jdk-21.jdk/Contents/Home/bin/{tool}{suffix}"),
            options,
        )
        .unwrap();
        zip.write_all(tool.as_bytes()).unwrap();
    }
    zip.finish().unwrap();

    let destination = temp.path().join("extracted");
    std::fs::create_dir_all(&destination).unwrap();
    extract(&archive_path, &destination).unwrap();
    let root = locate_jdk_root(&destination).unwrap();
    assert!(
        root.ends_with(Path::new("jdk-21.jdk").join("Contents").join("Home")),
        "unexpected JDK root `{}`",
        root.display()
    );
}
