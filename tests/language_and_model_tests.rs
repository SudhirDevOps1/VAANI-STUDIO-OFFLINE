use tempfile::tempdir;
use vaani_studio::language::{is_language_supported, pack_for_language, verified_languages};
use vaani_studio::models::{ModelManager, find_catalog_item};

#[test]
fn only_verified_tinyasr_languages_are_enabled() {
    assert_eq!(verified_languages().len(), 11);
    for code in ["hi", "en", "pa", "bn", "mr", "gu", "ta", "te", "kn", "ml", "ur"] {
        assert!(is_language_supported(code), "Expected verified language {code}");
        let pack = pack_for_language(code).unwrap();
        assert!(find_catalog_item(pack).is_some(), "Pack {pack} must exist in catalog");
    }
    // Bhojpuri must NOT be advertised/enabled without independent verification
    assert!(!is_language_supported("bho"));
    assert!(!is_language_supported("bhojpuri"));
}

#[test]
fn corrupted_or_gzipped_model_is_rejected_by_verifier() {
    let dir = tempdir().unwrap();
    let mgr = ModelManager::new(dir.path().to_path_buf()).unwrap();
    let item = find_catalog_item("hi-mr-ur").unwrap();

    // Write a fake gzip header (un-decompressed file) and ensure verifier rejects it
    let mut fake_gz = vec![0x1F, 0x8B, 0x08, 0x00];
    fake_gz.resize(4096, 0x00);
    std::fs::write(mgr.local_path(item), &fake_gz).unwrap();

    assert!(!mgr.verify_model_file(item).unwrap());
}
