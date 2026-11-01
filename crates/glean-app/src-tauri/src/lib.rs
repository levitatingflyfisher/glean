mod commands;
mod dto;
mod mobile;
mod state;

use commands::*;
use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            init_store,
            open_saved_store,
            reload_store,
            get_dashboard,
            list_transactions,
            transactions_with_tag,
            list_unreviewed,
            mark_reviewed,
            set_notes,
            mark_reviewed_with_tags,
            recategorize,
            bulk_recategorize,
            recategorize_with_tags,
            split_transaction,
            add_tags,
            list_all_tags,
            get_accounts,
            list_accounts,
            declare_account,
            get_tithing,
            get_category_spending,
            import_preview,
            import_commit,
            list_recent_import_batches,
            undo_import_batch,
            undo_last_import,
            preview_csv_columns,
            save_custom_parser,
            import_preview_with_custom,
            import_amazon_orders,
            find_amazon_matches,
            list_amazon_orders_count,
            add_transaction,
            get_config,
            update_config,
            add_categorization_rule,
            detect_transfers,
            link_transfer,
            list_conflict_files,
            resolve_conflict,
            get_yearly_monthly_data,
            export_transactions_csv,
            check_pdftotext,
            import_folder_preview,
            import_folder_commit,
            has_mixed_currencies,
            get_envelope_status,
            has_envelopes,
            copy_allocations_from_prior_month,
            set_envelope_allocation,
            move_envelope_allocation,
            get_to_be_budgeted,
            get_envelope_histories,
            list_recurrences,
            add_recurrence,
            update_recurrence,
            delete_recurrence,
            upcoming_recurrences,
            materialize_recurrence,
            get_account_balance,
            last_reconciliation,
            list_reconciliations,
            unreconciled_since,
            reconcile_account,
            get_goal_progress,
            spending_by_category,
            income_vs_expense,
            net_worth_trend,
            default_report_months,
            mobile::import_shared_file,
        ])
        .run(tauri::generate_context!())
        .expect("error running Glean");
}
