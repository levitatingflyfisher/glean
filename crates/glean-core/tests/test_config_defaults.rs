//! A `glean.toml` that omits a section still opens, with the defaults the
//! how-to's minimal config documents.
use glean_core::store::GleanStore;
use rust_decimal_macros::dec;

#[test]
fn a_config_without_tithing_or_sync_still_opens() {
    // Both sections used to be required by the schema: a hand-written
    // glean.toml without them failed to open with a serde error.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[import.accounts]\n").unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let cfg = store.get_config();
    assert_eq!(cfg.tithing.rate, dec!(0), "absent [tithing] is tithing off, as the how-to's minimal config");
    assert_eq!(cfg.tithing.base_accounts, vec!["income:salary".to_string()]);
    assert_eq!(cfg.tithing.paid_accounts, vec!["expenses:giving:tithing".to_string()]);
    assert_eq!(cfg.sync.journal_dir, ".");
    assert_eq!(cfg.sync.cache_path, ":memory:");
    assert!(store.tithing_status(2026).unwrap().off);
}

#[test]
fn a_partial_tithing_section_fills_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("glean.toml"), "[tithing]\nrate = 0.10\n").unwrap();
    let store = GleanStore::from_dir(dir.path()).unwrap();
    let cfg = store.get_config();
    assert_eq!(cfg.tithing.rate, dec!(0.10));
    assert_eq!(cfg.tithing.base_accounts, vec!["income:salary".to_string()]);
    assert!(cfg.tithing.exclude_accounts.is_empty());
}
