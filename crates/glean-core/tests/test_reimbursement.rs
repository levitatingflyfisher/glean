use glean_core::store::GleanStore;
use std::fs;
use tempfile::tempdir;
use uuid::Uuid;

fn minimal_toml() -> &'static str {
    r#"
[tithing]
base_accounts = ["income:salary"]
exclude_accounts = []
rate = 0.10

[sync]
journal_dir = "."
cache_path = ":memory:"
"#
}

const PARENT_UUID: &str = "aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa";
const CHILD_UUID:  &str = "bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb";

fn setup_reimbursement_journal(dir: &std::path::Path) -> std::path::PathBuf {
    let journal_path = dir.join("march.journal");
    fs::write(
        &journal_path,
        format!(
            "2026-03-14 * Salad Place\n    \
             ; glean-id: {PARENT_UUID}\n    \
             expenses:food:restaurants    $60.00\n    \
             liabilities:credit:amex     -$60.00\n\n\
             2026-03-17 * Venmo from @example-friend\n    \
             ; glean-id: {CHILD_UUID}\n    \
             assets:venmo                 $30.00\n    \
             expenses:food:restaurants   -$30.00\n"
        ),
    )
    .unwrap();
    journal_path
}

#[test]
fn link_reimbursement_writes_journal_comment() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    let journal_path = setup_reimbursement_journal(dir.path());

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let child_id:  Uuid = CHILD_UUID.parse().unwrap();
    let parent_id: Uuid = PARENT_UUID.parse().unwrap();
    store.link_reimbursement(child_id, parent_id).unwrap();

    let content = fs::read_to_string(&journal_path).unwrap();
    assert!(
        content.contains(&format!("glean-reimbursement-of: {PARENT_UUID}")),
        "child journal must contain glean-reimbursement-of tag"
    );
}

#[test]
fn link_reimbursement_updates_sqlite() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    setup_reimbursement_journal(dir.path());

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let child_id:  Uuid = CHILD_UUID.parse().unwrap();
    let parent_id: Uuid = PARENT_UUID.parse().unwrap();
    store.link_reimbursement(child_id, parent_id).unwrap();

    // Reload the store from the updated journal — reimburses must be populated
    let store2 = GleanStore::from_dir(dir.path()).unwrap();
    let all = store2.export_transactions(None, None).unwrap();
    let child = all.iter().find(|t| t.id == child_id).unwrap();
    assert_eq!(
        child.reimburses,
        Some(parent_id),
        "after link_reimbursement, child.reimburses must equal parent UUID"
    );
}

#[test]
fn link_reimbursement_returns_error_for_unknown_uuid() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let nonexistent: Uuid = "ffffffff-ffff-4fff-bfff-ffffffffffff".parse().unwrap();
    let other:       Uuid = "eeeeeeee-eeee-4eee-beee-eeeeeeeeeeee".parse().unwrap();

    assert!(
        store.link_reimbursement(nonexistent, other).is_err(),
        "linking non-existent child must return an error"
    );
}

#[test]
fn reimbursements_for_returns_child_transactions() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    setup_reimbursement_journal(dir.path());

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let child_id:  Uuid = CHILD_UUID.parse().unwrap();
    let parent_id: Uuid = PARENT_UUID.parse().unwrap();
    store.link_reimbursement(child_id, parent_id).unwrap();

    let reimbursements = store.reimbursements_for(parent_id).unwrap();
    assert_eq!(reimbursements.len(), 1, "parent must have 1 reimbursement");
    assert_eq!(reimbursements[0].id, child_id);
}

#[test]
fn reimbursements_for_returns_empty_when_none() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("glean.toml"), minimal_toml()).unwrap();
    setup_reimbursement_journal(dir.path());

    let store = GleanStore::from_dir(dir.path()).unwrap();
    let parent_id: Uuid = PARENT_UUID.parse().unwrap();

    // No link_reimbursement called — should return empty
    let reimbursements = store.reimbursements_for(parent_id).unwrap();
    assert!(reimbursements.is_empty(), "unlinked parent must have no reimbursements");
}
