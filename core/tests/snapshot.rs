use gladsheim_core::snapshot::save;
use std::fs;

#[test]
fn keep_existing_checkout_and_restore_bytes() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("checkout");
    let storage = root.path().join("separate storage");
    fs::create_dir_all(source.join(".git"))?;
    fs::create_dir_all(source.join("empty"))?;
    fs::create_dir(&storage)?;
    fs::write(source.join(".git/config"), "private")?;
    fs::write(source.join("tracked"), "changed")?;
    fs::write(source.join("new"), [0, 255, 1])?;
    assert!(save(&source, &source).is_err());
    let receipt = save(&source, &storage)?;
    assert!(receipt.matches_source(&source)?);
    fs::write(source.join("tracked"), "later")?;
    assert!(!receipt.matches_source(&source)?);
    let restored = receipt.restore(root.path())?;
    assert_ne!(source, restored);
    assert!(!restored.join(".git").exists());
    assert!(restored.join("empty").is_dir());
    assert_eq!(fs::read(restored.join("new"))?, [0, 255, 1]);
    assert_eq!(fs::read(restored.join("tracked"))?, b"changed");
    assert_eq!(fs::read(source.join("tracked"))?, b"later");
    assert_eq!(fs::read(source.join(".git/config"))?, b"private");
    Ok(())
}

#[test]
fn damage_blocks_restore_and_verification() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("src");
    fs::create_dir(&source)?;
    fs::write(source.join("a"), "before")?;
    let receipt = save(&source, root.path())?;
    let file = receipt.directory.join("tree/a");
    fs::write(&file, "after!")?;
    assert!(receipt.restore(root.path()).is_err());
    fs::remove_file(&file)?;
    assert!(receipt.matches_source(&source).is_err());
    fs::write(&file, "before")?;
    fs::write(receipt.directory.join("manifest.json"), "[]")?;
    assert!(receipt.restore(root.path()).is_err());
    assert_eq!(fs::read_dir(root.path())?.count(), 2);
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuse_external_links() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("src");
    fs::create_dir(&source)?;
    std::os::unix::fs::symlink(root.path(), source.join("loop"))?;
    assert!(save(&source, root.path()).is_err());
    assert_eq!(fs::read_dir(root.path())?.count(), 1);
    Ok(())
}
