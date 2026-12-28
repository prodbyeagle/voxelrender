use super::*;

#[test]
fn only_a_missing_file_is_empty() {
    let path = std::env::temp_dir().join(format!("brick-files-{}", std::process::id()));
    assert_eq!(read_text(&path), Ok(None));
    write(&path, b"f\xFCr").unwrap();
    assert!(read_text(&path).is_err(), "Latin-1 is no UTF-8");
    assert_eq!(read(&path), Ok(Some(b"f\xFCr".to_vec())));
    write(&path, "für").unwrap();
    assert_eq!(read_text(&path), Ok(Some("für".into())));
    assert!(!with_ending(&path, ".new").exists());
    fs::remove_file(&path).unwrap();
}

#[test]
fn a_file_stays_whole_if_the_new_one_cannot_be_written() {
    let folder = std::env::temp_dir().join(format!("brick-files-full-{}", std::process::id()));
    let path = folder.join("a.cfg");
    // Something is in the way of the new file.
    fs::create_dir_all(with_ending(&path, ".new")).unwrap();
    fs::write(&path, "old").unwrap();
    assert!(write(&path, "new").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "old");
    fs::remove_dir_all(&folder).unwrap();
}
