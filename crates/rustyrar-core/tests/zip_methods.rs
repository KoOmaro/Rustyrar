//! ZIP archives of 7-Zip, with the compression methods that other programs use.
#![cfg(unix)]

use rustyrar_core::{
    CancelToken, ExtractOptions, ExtractTarget, ProgressTracker, extract_archive, list_archive,
    preview_entry, test_archive,
};
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn have_7z() -> bool {
    let found = Command::new("7z").output().is_ok();
    if !found {
        println!("note: 7z is not installed, so this test did nothing");
    }
    found
}

fn run_7z(dir: &Path, args: &[&str]) {
    let out = Command::new("7z")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
}

/// Bytes that no format can make smaller.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

#[test]
fn zip_methods_of_seven_zip_can_be_read() {
    if !have_7z() {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let path = |name: &str| tmp.path().join(name);
    fs::create_dir(path("src")).unwrap();
    fs::write(path("src/a.txt"), b"some text ".repeat(5000)).unwrap();
    // The repeats are 50 KB apart. Deflate64 can look back 64 KB, Deflate only 32 KB.
    fs::write(path("src/b.bin"), noise(50_000).repeat(3)).unwrap();

    let cases: [(&str, &[&str]); 7] = [
        ("Stored", &["-mm=Copy"]),
        ("Deflated", &["-mm=Deflate"]),
        ("Deflate64", &["-mm=Deflate64"]),
        ("Deflate64", &["-mm=Deflate64", "-ppw"]),
        ("Deflate64", &["-mm=Deflate64", "-ppw", "-mem=AES256"]),
        ("Bzip2", &["-mm=BZip2"]),
        ("Lzma", &["-mm=LZMA"]),
    ];
    for (method, options) in cases {
        let archive = path("t.zip");
        run_7z(tmp.path(), &[&["a"], options, &["t.zip", "src"]].concat());
        let password = options.contains(&"-ppw").then_some("pw");

        let tracker = ProgressTracker::noop("test");
        test_archive(&archive, password, &tracker, &CancelToken::new())
            .unwrap_or_else(|e| panic!("{options:?}: {e}"));
        preview_entry(&archive, "src/a.txt", password).unwrap();
        let opts = ExtractOptions {
            archive_path: archive.clone(),
            target: ExtractTarget::Custom(path("out")),
            password: password.map(str::to_owned),
            selected_entries: Vec::new(),
            overwrite: true,
            name_encoding: Default::default(),
        };
        extract_archive(&opts, 0, &tracker, &CancelToken::new()).unwrap();
        for file in ["a.txt", "b.bin"] {
            let same = fs::read(path("out/src").join(file)).unwrap()
                == fs::read(path("src").join(file)).unwrap();
            assert!(same, "{options:?}: {file}");
        }

        let listing = list_archive(&archive, password).unwrap();
        let text = listing.entries.iter().find(|e| e.path == "src/a.txt");
        assert_eq!(text.unwrap().method.as_deref(), Some(method), "{options:?}");

        fs::remove_dir_all(path("out")).unwrap();
        fs::remove_file(archive).unwrap();
    }
}
