//! The limit of an amount (DEC-771) on the opening balance that recording a workbook moves.

use mrk_fixtures::household_mixed;
use mrk_money::MAX_AMOUNT_MINOR;
use pretty_assertions::assert_eq;

use super::workbook::{MARKET, all_labels, net};
use super::*;

/// What was bought in the file goes back into the opening balance, so that today's stays: up to the
/// limit it is recorded, and one peso over it nothing is.
#[test]
fn a_workbook_that_takes_an_opening_balance_over_the_limit_is_refused_whole() {
    for over in [0, 1] {
        let mut env = Env::new(&format!("wb-limit-{over}"));
        let year = household_mixed(3);
        let bought = -net(&year, |r| r.label == MARKET);
        assert!(bought > 0);
        let before = MAX_AMOUNT_MINOR - bought + over;
        let opening = json!({ "amount": clp(before), "date": "2024-01-01" });
        env.account(
            "wallet",
            json!({ "kind": "cash", "openingBalance": opening }),
        );
        let mut labels = all_labels();
        labels[2]["accountId"] = json!(env.accounts["wallet"]);
        let book = env.opened_whole(&year, labels);
        if over == 0 {
            env.record(&book["batch"]);
            let kept = Some((MAX_AMOUNT_MINOR, "2024-01-01".to_owned()));
            assert_eq!(env.held("wallet"), (before, kept));
        } else {
            let id = json!({ "id": book["batch"]["id"] });
            let error = env.refused("import_commit", id);
            assert_eq!(error.code, ErrorCode::Validation);
        }
    }
}
