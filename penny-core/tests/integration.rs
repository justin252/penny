use chrono::NaiveDate;
use penny_core::categorize::categorize;
use penny_core::config::Config;
use penny_core::db;
use penny_core::db::balance::query_balances;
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

    let transactions = import::parse_csv(csv.as_bytes(), &schema).unwrap();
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

    let transactions = import::parse_csv(csv.as_bytes(), &schema).unwrap();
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
    let txns = import::parse_csv(csv.as_bytes(), &schema).unwrap();
    assert_eq!(txns.len(), 1);
    assert_eq!(txns[0].amount, Decimal::new(-4250, 2));
}

#[test]
fn import_then_budget_status() {
    let conn = setup();
    let schema = formats::amex();
    let config = Config::default();

    let csv = "\
Date,Description,Amount,Extended Details,Appears On Your Statement As,Address,City/State,Zip Code,Country,Reference,Category\n\
02/01/2026,COFFEE SHOP,4.50,,,,,,,,Restaurant-Café\n\
02/05/2026,GROCERY STORE,87.33,,,,,,,,Merchandise & Supplies-Groceries\n\
02/10/2026,UBER RIDE,23.45,,,,,,,,Transportation-Ride Share\n\
02/15/2026,DINNER OUT,45.00,,,,,,,,Restaurant-Bar & Café\n";

    let transactions = import::parse_csv(csv.as_bytes(), &schema).unwrap();
    let acct_id = db::accounts::ensure_account(&conn, "Amex Gold", Some("credit")).unwrap();
    import::import_transactions(
        &conn,
        &transactions,
        acct_id,
        &config.categorize.rules,
        &schema,
    )
    .unwrap();

    // Set budgets
    db::budgets::create_budget(&conn, "Food", "monthly", Decimal::new(200, 0), 0.8).unwrap();
    db::budgets::create_budget(&conn, "Transport", "monthly", Decimal::new(50, 0), 0.8).unwrap();

    // Check budget status
    let statuses = db::budgets::query_budget_status(&conn, "2026-02").unwrap();
    assert_eq!(statuses.len(), 2);

    // Food: coffee(4.50) + grocery(87.33) + dinner(45.00) = 136.83
    let food = statuses.iter().find(|s| s.category_path == "Food").unwrap();
    assert_eq!(food.spent, Decimal::new(13683, 2));
    assert!(!food.over_budget);

    // Transport: uber(23.45), budget 50 => under budget
    let transport = statuses
        .iter()
        .find(|s| s.category_path == "Transport")
        .unwrap();
    assert_eq!(transport.spent, Decimal::new(2345, 2));
    assert!(!transport.over_budget);
}

#[test]
fn goal_lifecycle() {
    let conn = setup();
    let today = NaiveDate::from_ymd_opt(2026, 2, 27).unwrap();
    let deadline = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();

    let acct = db::accounts::ensure_account(&conn, "Savings", Some("savings")).unwrap();

    // Create goal
    let id = db::goals::create_goal(
        &conn,
        "Emergency Fund",
        Decimal::new(10000, 0),
        Some(deadline),
        Some(acct),
    )
    .unwrap();

    // Add savings over time
    db::goals::update_goal_amount(&conn, id, Decimal::new(2500, 0)).unwrap();
    db::goals::update_goal_amount(&conn, id, Decimal::new(1000, 0)).unwrap();

    // Check progress
    let goals = db::goals::query_goals(&conn, Some("active"), today).unwrap();
    assert_eq!(goals.len(), 1);
    let g = &goals[0];
    assert_eq!(g.current, Decimal::new(3500, 0));
    assert_eq!(g.remaining, Decimal::new(6500, 0));
    assert!(g.percent_complete > 34.0 && g.percent_complete < 36.0);
    assert!(g.days_left.unwrap() > 0);
    assert!(g.required_per_month.is_some());

    // Complete goal
    db::goals::update_goal_status(&conn, id, "completed").unwrap();
    let active = db::goals::query_goals(&conn, Some("active"), today).unwrap();
    assert!(active.is_empty());
}
