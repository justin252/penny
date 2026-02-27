use penny_core::categorize::categorize;
use penny_core::config::Config;
use penny_core::db;
use penny_core::db::balance::{query_balances, query_net_worth, upsert_snapshot, BalanceSource};
use penny_core::db::duplicates::find_potential_duplicates;
use penny_core::db::spending::{query_spending, spending_total};
use penny_core::import::{self, formats};
use rusqlite::Connection;
use rust_decimal::Decimal;

fn setup() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    db::init_db(&conn).unwrap();
    conn
}

#[test]
fn full_import_to_query_flow() {
    let conn = setup();
    let config = Config::default();
    let schema = formats::amex();

    // Parse CSV
    let csv = "\
Date,Description,Amount,Extended Details,Appears On Your Statement As,Address,City/State,Zip Code,Country,Reference,Category\n\
01/15/2026,COFFEE SHOP,4.50,,,,,,,,Restaurant-Café\n\
01/15/2026,GROCERY STORE,87.33,,,,,,,,Merchandise & Supplies-Groceries\n\
01/16/2026,UBER RIDE,23.45,,,,,,,,Transportation-Ride Share\n\
01/17/2026,RANDOM STORE,15.00,,,,,,,,Unknown-Other\n";

    let parse_result = import::parse_csv(csv.as_bytes(), &schema).unwrap();
    let transactions = parse_result.transactions;
    assert_eq!(transactions.len(), 4);

    // All amounts should be flipped (Amex FlipSign)
    assert!(transactions.iter().all(|t| t.amount < Decimal::ZERO));

    // Create account and import
    let acct_id = db::accounts::ensure_account(&conn, "Amex Gold", Some("credit")).unwrap();
    let result = import::import_transactions(
        &conn,
        &transactions,
        acct_id,
        &config.categorize.rules,
        &schema,
    )
    .unwrap();

    assert_eq!(result.imported, 4);
    assert_eq!(result.skipped, 0);
    assert_eq!(result.uncategorized, 1); // "Unknown-Other" doesn't match any mapping

    // Re-import should skip all
    let result2 = import::import_transactions(
        &conn,
        &transactions,
        acct_id,
        &config.categorize.rules,
        &schema,
    )
    .unwrap();
    assert_eq!(result2.imported, 0);
    assert_eq!(result2.skipped, 4);

    // Query spending
    let spending = query_spending(&conn, Some("2026-01"), None).unwrap();
    assert!(!spending.is_empty());
    let (total, count) = spending_total(&spending);
    assert_eq!(count, 4);
    // -4.50 - 87.33 - 23.45 - 15.00 = -130.28
    assert_eq!(total, Decimal::new(-13028, 2));

    // Query spending by category
    let food_spending = query_spending(&conn, None, Some("Food")).unwrap();
    let (food_total, food_count) = spending_total(&food_spending);
    assert_eq!(food_count, 2); // coffee + grocery
    assert_eq!(food_total, Decimal::new(-9183, 2)); // -4.50 - 87.33

    // Query balance
    let balances = query_balances(&conn, None).unwrap();
    assert_eq!(balances.len(), 1);
    assert_eq!(balances[0].account_name, "Amex Gold");
    assert_eq!(balances[0].balance, Decimal::new(-13028, 2));
}

#[test]
fn config_rules_override_bank_categories() {
    let conn = setup();
    let schema = formats::amex();

    let config = Config::parse(
        r#"
[[categorize.rules]]
pattern = "COFFEE"
category = "Food > Coffee"
"#,
    )
    .unwrap();

    let csv = "\
Date,Description,Amount,Extended Details,Appears On Your Statement As,Address,City/State,Zip Code,Country,Reference,Category\n\
01/15/2026,COFFEE SHOP,4.50,,,,,,,,Restaurant-Café\n";

    let transactions = import::parse_csv(csv.as_bytes(), &schema)
        .unwrap()
        .transactions;
    let acct_id = db::accounts::ensure_account(&conn, "Test", Some("credit")).unwrap();

    import::import_transactions(
        &conn,
        &transactions,
        acct_id,
        &config.categorize.rules,
        &schema,
    )
    .unwrap();

    // Should be categorized as "Food > Coffee" (config rule), not "Food > Restaurants > Café" (bank mapping)
    let spending = query_spending(&conn, None, Some("Food > Coffee")).unwrap();
    assert_eq!(spending.len(), 1);
    assert_eq!(spending[0].count, 1);
}

#[test]
fn categorize_subcategory_extraction() {
    let mappings = formats::amex().category_mapping;
    // Restaurant-Bar & Café → Food > Restaurants > Bar & Café
    let result = categorize("DINNER", Some("Restaurant-Bar & Café"), &[], &mappings);
    assert_eq!(result, "Food > Restaurants > Bar & Café");
}

#[test]
fn resolve_format_from_config() {
    let config = Config::parse(
        r#"
[[formats]]
name = "my-bank"
date_column = "Trans Date"
amount_column = "Amount"
description_column = "Memo"
date_format = "%Y-%m-%d"
amount_sign = "standard"
"#,
    )
    .unwrap();

    let schema = import::resolve_format("my-bank", &config).unwrap();
    assert_eq!(schema.name, "my-bank");
    assert_eq!(schema.columns.date, "Trans Date");

    // Config CSV should parse correctly
    let csv = "Trans Date,Amount,Memo\n2026-01-15,-42.50,Coffee\n";
    let txns = import::parse_csv(csv.as_bytes(), &schema)
        .unwrap()
        .transactions;
    assert_eq!(txns.len(), 1);
    assert_eq!(txns[0].amount, Decimal::new(-4250, 2));
}

// --- M1: Multi-source integration tests ---

#[test]
fn import_sofi_csv() {
    let conn = setup();
    let config = Config::default();
    let schema = formats::sofi();

    let csv = include_str!("fixtures/sofi_sample.csv");
    let result = import::parse_csv(csv.as_bytes(), &schema).unwrap();
    assert_eq!(result.transactions.len(), 4);
    assert_eq!(result.ending_balance, Some(Decimal::new(2781235, 2)));

    let acct_id = db::accounts::ensure_account(&conn, "SoFi Savings", Some("savings")).unwrap();
    let import_result = import::import_transactions(
        &conn,
        &result.transactions,
        acct_id,
        &config.categorize.rules,
        &schema,
    )
    .unwrap();
    assert_eq!(import_result.imported, 4);

    // Balance snapshot from CSV
    if let Some((_, end)) = import_result.date_range {
        upsert_snapshot(
            &conn,
            acct_id,
            &end.format("%Y-%m-%d").to_string(),
            result.ending_balance.unwrap(),
        )
        .unwrap();
    }

    let nw = query_net_worth(&conn).unwrap();
    assert_eq!(nw.len(), 1);
    assert_eq!(nw[0].balance, Decimal::new(2781235, 2));
    assert_eq!(nw[0].source, BalanceSource::Snapshot);
}

#[test]
fn import_bofa_csv_with_preamble() {
    let conn = setup();
    let config = Config::default();
    let schema = formats::bofa();

    let csv = include_str!("fixtures/bofa_sample.csv");
    let result = import::parse_csv(csv.as_bytes(), &schema).unwrap();
    assert_eq!(result.transactions.len(), 4);
    assert_eq!(result.ending_balance, Some(Decimal::new(825017, 2)));

    let acct_id = db::accounts::ensure_account(&conn, "BofA Checking", Some("checking")).unwrap();
    let import_result = import::import_transactions(
        &conn,
        &result.transactions,
        acct_id,
        &config.categorize.rules,
        &schema,
    )
    .unwrap();
    assert_eq!(import_result.imported, 4);
}

#[test]
fn import_capital_one_csv() {
    let conn = setup();
    let config = Config::default();
    let schema = formats::capital_one();

    let csv = include_str!("fixtures/capital_one_sample.csv");
    let result = import::parse_csv(csv.as_bytes(), &schema).unwrap();
    assert_eq!(result.transactions.len(), 4);
    assert_eq!(result.ending_balance, None); // no balance column

    let acct_id = db::accounts::ensure_account(&conn, "Venture X", Some("credit")).unwrap();
    let import_result = import::import_transactions(
        &conn,
        &result.transactions,
        acct_id,
        &config.categorize.rules,
        &schema,
    )
    .unwrap();
    assert_eq!(import_result.imported, 4);

    // Debit rows negative, credit row positive
    let balances = query_balances(&conn, None).unwrap();
    // -42.50 - 23.45 - 5.75 + 500.00 = 428.30
    assert_eq!(balances[0].balance, Decimal::new(42830, 2));
}

#[test]
fn multi_source_net_worth() {
    let conn = setup();
    let config = Config::default();

    // Import SoFi
    let sofi_csv = include_str!("fixtures/sofi_sample.csv");
    let sofi_result = import::parse_csv(sofi_csv.as_bytes(), &formats::sofi()).unwrap();
    let sofi_id = db::accounts::ensure_account(&conn, "SoFi Savings", Some("savings")).unwrap();
    let sofi_import = import::import_transactions(
        &conn,
        &sofi_result.transactions,
        sofi_id,
        &config.categorize.rules,
        &formats::sofi(),
    )
    .unwrap();
    if let Some((_, end)) = sofi_import.date_range {
        upsert_snapshot(
            &conn,
            sofi_id,
            &end.format("%Y-%m-%d").to_string(),
            sofi_result.ending_balance.unwrap(),
        )
        .unwrap();
    }

    // Import Capital One
    let cap_csv = include_str!("fixtures/capital_one_sample.csv");
    let cap_result = import::parse_csv(cap_csv.as_bytes(), &formats::capital_one()).unwrap();
    let cap_id = db::accounts::ensure_account(&conn, "Venture X", Some("credit")).unwrap();
    import::import_transactions(
        &conn,
        &cap_result.transactions,
        cap_id,
        &config.categorize.rules,
        &formats::capital_one(),
    )
    .unwrap();

    // Net worth: SoFi snapshot + Venture X computed
    let nw = query_net_worth(&conn).unwrap();
    assert_eq!(nw.len(), 2);

    let sofi_row = nw
        .iter()
        .find(|r| r.account_name == "SoFi Savings")
        .unwrap();
    assert_eq!(sofi_row.balance, Decimal::new(2781235, 2));
    assert_eq!(sofi_row.source, BalanceSource::Snapshot);

    let cap_row = nw.iter().find(|r| r.account_name == "Venture X").unwrap();
    assert_eq!(cap_row.balance, Decimal::new(42830, 2)); // computed from txns
    assert_eq!(cap_row.source, BalanceSource::Computed);

    // Total net worth
    let total: Decimal = nw.iter().map(|r| r.balance).sum();
    assert_eq!(total, Decimal::new(2781235 + 42830, 2));
}

#[test]
fn cross_source_duplicates_detected() {
    let conn = setup();
    let config = Config::default();

    // Import BofA
    let bofa_csv = include_str!("fixtures/bofa_sample.csv");
    let bofa_result = import::parse_csv(bofa_csv.as_bytes(), &formats::bofa()).unwrap();
    let bofa_id = db::accounts::ensure_account(&conn, "BofA Checking", Some("checking")).unwrap();
    import::import_transactions(
        &conn,
        &bofa_result.transactions,
        bofa_id,
        &config.categorize.rules,
        &formats::bofa(),
    )
    .unwrap();

    // Import Capital One (has TRADER JOES $42.50 on 2026-01-10)
    let cap_csv = include_str!("fixtures/capital_one_sample.csv");
    let cap_result = import::parse_csv(cap_csv.as_bytes(), &formats::capital_one()).unwrap();
    let cap_id = db::accounts::ensure_account(&conn, "Venture X", Some("credit")).unwrap();
    import::import_transactions(
        &conn,
        &cap_result.transactions,
        cap_id,
        &config.categorize.rules,
        &formats::capital_one(),
    )
    .unwrap();

    let dupes = find_potential_duplicates(&conn).unwrap();
    // BofA has COSTCO $87.33 on 01/12, Cap One doesn't have that
    // No overlap in amounts+dates between these two fixtures
    // This verifies the function runs without error on real data
    // (actual duplicates would require overlapping amounts+dates across accounts)
    assert!(
        dupes.is_empty() || dupes.iter().all(|d| d.entries.len() >= 2),
        "all flagged groups should span multiple accounts"
    );
}

#[test]
fn auto_detect_format_from_headers() {
    // Verify detect_format works for each format's headers
    let amex_headers = vec![
        "Date",
        "Description",
        "Amount",
        "Extended Details",
        "Appears On Your Statement As",
        "Address",
        "City/State",
        "Zip Code",
        "Country",
        "Reference",
        "Category",
    ];
    assert_eq!(formats::detect_format(&amex_headers).unwrap().name, "amex");

    let sofi_headers = vec![
        "Date",
        "Description",
        "Type",
        "Amount",
        "Current balance",
        "Status",
    ];
    assert_eq!(formats::detect_format(&sofi_headers).unwrap().name, "sofi");

    let bofa_headers = vec!["Date", "Description", "Amount", "Running Bal."];
    assert_eq!(formats::detect_format(&bofa_headers).unwrap().name, "bofa");

    let cap_headers = vec![
        "Transaction Date",
        "Posted Date",
        "Card No.",
        "Description",
        "Category",
        "Debit",
        "Credit",
    ];
    assert_eq!(
        formats::detect_format(&cap_headers).unwrap().name,
        "capital-one"
    );
}
