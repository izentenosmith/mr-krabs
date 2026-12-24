//! Acceptance tests for M3 slice R1 (recurring shares): REQ-216.
//! Every test acts through `commands::dispatch` on an app opened on a temp file; what was
//! persisted (shares, change log) is read back through a second connection.
//! One test per brief criterion, named after it (`.workflow/brief.md`, Acceptance tests).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_money::parse_percent_es_cl;
use mrk_store::Store;
use serde_json::{Value, json};

struct Env {
    dir: PathBuf,
    path: PathBuf,
    app: App,
    me: String,
    partner: String,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-r1s-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mrkrabs.sqlite");
        let mut app = App::open(&path).unwrap();
        app.set_today(Some("2030-12-31")).unwrap();
        let mut env = Self {
            dir,
            path,
            app,
            me: String::new(),
            partner: String::new(),
        };
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env.me = env.ok("app_bootstrap", json!({}))["me"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        env.partner = env.ok(
            "member_add",
            json!({ "input": { "displayName": "Pareja", "color": "member_b" } }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned();
        env
    }

    fn call(&mut self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app, name, args)
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args.clone())
            .unwrap_or_else(|e| panic!("{name} {args} failed: {e} {:?}", e.fields))
    }
    fn err(&mut self, name: &str, args: Value) -> ApiError {
        match self.call(name, args.clone()) {
            Ok(v) => panic!("{name} {args} succeeded: {v}"),
            Err(e) => e,
        }
    }

    fn raw(&self) -> Store {
        Store::open(&self.path).unwrap()
    }
    fn int(&self, sql: &str) -> i64 {
        self.raw()
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }
    fn texts(&self, sql: &str) -> Vec<String> {
        let raw = self.raw();
        let mut st = raw.connection().prepare(sql).unwrap();
        st.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Everything a command could have written, to prove a refused one wrote nothing.
    fn state(&self) -> String {
        let mut out = Vec::new();
        for t in [
            "account",
            "external_participant",
            "journal_entry",
            "posting",
            "entry_share",
            "recurring_rule",
            "recurring_rule_posting",
            "recurring_rule_share",
            "change_log",
        ] {
            let raw = self.raw();
            let mut st = raw
                .connection()
                .prepare(&format!("SELECT * FROM {t}"))
                .unwrap();
            let cols = st.column_count();
            let mut rows: Vec<String> = st
                .query_map([], |r| {
                    Ok((0..cols)
                        .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                        .collect::<Vec<_>>()
                        .join(","))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            rows.sort();
            out.push(format!("{t}:{}", rows.join(";")));
        }
        out.join("|")
    }

    fn account_with(&mut self, input: Value) -> String {
        self.ok("account_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    /// A personal checking account owned by `owner`, in `currency`, with `visibility`.
    fn personal(&mut self, name: &str, owner: &str, currency: &str, visibility: &str) -> String {
        self.account_with(json!({
            "name": name, "kind": "checking", "currency": currency, "scope": "personal",
            "ownerMemberId": owner, "visibility": visibility
        }))
    }
    fn mine(&mut self, name: &str) -> String {
        let me = self.me.clone();
        self.personal(name, &me, "CLP", "shared_full")
    }
    fn household(&mut self, name: &str) -> String {
        self.account_with(json!({ "name": name, "kind": "checking", "currency": "CLP" }))
    }

    fn upsert(&mut self, input: Value) -> Value {
        self.ok("recurring_upsert", json!({ "input": input }))
    }
    fn list_rule(&mut self, id: &str) -> Value {
        self.ok("recurring_list", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("rule {id} not listed"))
    }
    /// Posts the rule's next occurrence with `amount` (es-CL text, CLP); answers the entry.
    fn post_next(&mut self, rule: &str, amount: &str) -> Value {
        let next = self.list_rule(rule)["nextDate"]
            .as_str()
            .unwrap()
            .to_owned();
        self.ok(
            "recurring_post",
            json!({ "input": { "ruleId": rule, "occurrenceDate": next, "amount": clp(amount) } }),
        )
    }
    fn get(&mut self, id: &str) -> Value {
        self.ok("tx_get", json!({ "id": id }))
    }
    fn live_rule_shares(&self, rule: &str) -> i64 {
        self.int(&format!(
            "SELECT count(*) FROM recurring_rule_share WHERE rule_id = '{rule}' AND deleted = 0"
        ))
    }
    fn share_log_rows(&self) -> i64 {
        self.int("SELECT count(*) FROM change_log WHERE entity = 'recurring_rule_share'")
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ───────────────────────────── helpers ─────────────────────────────

fn clp(amount: &str) -> Value {
    json!({ "amount": amount, "currency": "CLP" })
}
fn rent() -> String {
    seed_id("expense.fixed.housing")
}
fn salary() -> String {
    seed_id("income.salary")
}
fn m(id: &str) -> Value {
    json!({ "memberId": id })
}
fn p(id: &str) -> Value {
    json!({ "participantId": id })
}
fn friend(name: &str) -> Value {
    json!({ "newParticipantName": name })
}
fn valued(mut part: Value, value: &str) -> Value {
    part["value"] = json!(value);
    part
}
fn equal(parts: Vec<Value>) -> Value {
    json!({ "mode": "equal", "parts": parts })
}
fn percent(parts: Vec<Value>) -> Value {
    json!({ "mode": "percent", "parts": parts })
}
fn fixed(parts: Vec<Value>) -> Value {
    json!({ "mode": "fixed", "parts": parts })
}
/// A monthly bill rule paid from `account`, starting 2026-11-05, optionally split.
fn bill(account: &str, split: Option<Value>) -> Value {
    let mut v = json!({
        "name": "Arriendo", "kind": "bill",
        "template": { "type": "expense", "accountId": account, "categoryId": rent() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
        "startDate": "2026-11-05", "description": "Arriendo depto"
    });
    if let Some(s) = split {
        v["split"] = s;
    }
    v
}
fn with_id(mut v: Value, id: &str) -> Value {
    v["id"] = json!(id);
    v
}
fn id_of(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}
/// `(memberId | participantId, bp, weightText)` of a rule's read-back split, in DTO order.
fn weights(rule: &Value) -> Vec<(String, i64, String)> {
    rule["split"]["parts"]
        .as_array()
        .unwrap_or_else(|| panic!("no split in {rule}"))
        .iter()
        .map(|p| {
            let who = p["memberId"]
                .as_str()
                .or(p["participantId"].as_str())
                .unwrap()
                .to_owned();
            (
                who,
                p["weight"]["bp"].as_i64().unwrap(),
                p["weightText"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}
fn sorted_weights(rule: &Value) -> Vec<(String, i64, String)> {
    let mut w = weights(rule);
    w.sort();
    w
}
fn friend_id(rule: &Value) -> String {
    rule["split"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|p| p["participantId"].as_str())
        .unwrap()
        .to_owned()
}
/// `(memberId | participantId, minor)` of an entry's read-back split, sorted.
fn shares(detail: &Value) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = detail["split"]["shares"]
        .as_array()
        .unwrap_or_else(|| panic!("no split in {detail}"))
        .iter()
        .map(|s| {
            let who = s["memberId"]
                .as_str()
                .or(s["participantId"].as_str())
                .unwrap()
                .to_owned();
            (who, s["amount"]["minor"].as_str().unwrap().parse().unwrap())
        })
        .collect();
    out.sort();
    out
}
fn pairs(list: &[(&str, i64)]) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = list.iter().map(|(w, a)| ((*w).to_owned(), *a)).collect();
    out.sort();
    out
}
/// The oracle: `total` split by `weights` with largest remainders, ties to the earliest
/// index, the payer listed first (DEC-200 Q3). Written here from the rule, not from the code.
fn expected(total: i64, people: &[(&str, i64)]) -> Vec<(String, i64)> {
    let sum: i64 = people.iter().map(|(_, w)| w).sum();
    let mut parts: Vec<i64> = people.iter().map(|(_, w)| total * w / sum).collect();
    let mut rest: Vec<(i64, usize)> = people
        .iter()
        .enumerate()
        .map(|(i, (_, w))| ((total * w) % sum, i))
        .collect();
    rest.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut left = total - parts.iter().sum::<i64>();
    for (_, i) in rest {
        if left == 0 {
            break;
        }
        parts[i] += 1;
        left -= 1;
    }
    pairs(
        &people
            .iter()
            .zip(parts)
            .map(|((w, _), a)| (*w, a))
            .collect::<Vec<_>>(),
    )
}
fn field(e: &ApiError, code: ErrorCode, name: &str, reason: &str) {
    assert_eq!(e.code, code, "{e}");
    let got = e.fields.as_ref().and_then(|f| f.get(name).cloned());
    assert_eq!(
        got.as_deref(),
        Some(format!("errors.field.{reason}").as_str()),
        "expected {name}: {reason}, got {e} {:?}",
        e.fields
    );
}
fn unknown() -> &'static str {
    "0190f0f0-0000-7000-8000-000000000000"
}
/// Stored template legs of a rule: every `amount_minor`, sorted.
fn template_amounts(env: &Env, rule: &str) -> Vec<String> {
    let mut v = env.texts(&format!(
        "SELECT CAST(amount_minor AS TEXT) FROM recurring_rule_posting \
         WHERE rule_id = '{rule}' AND deleted = 0"
    ));
    v.sort();
    v
}

// ───────────────────────────── criteria ─────────────────────────────

/// AC1 (tracer): a 3-way percent rule with a friend saves, reads back its weights, and
/// posts exact shares through the shared-expense path (payer, Por cobrar).
#[test]
fn ac01_a_three_way_percent_rule_posts_exact_shares() {
    let mut env = Env::new("ac01");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let split = percent(vec![
        valued(m(&me), "50"),
        valued(m(&partner), "30"),
        valued(friend("Carla"), "20"),
    ]);
    let rule = env.upsert(bill(&card, Some(split)));
    let id = id_of(&rule);
    let listed = env.list_rule(&id);
    assert_eq!(listed["split"]["mode"], "percent", "{listed}");
    let carla = friend_id(&listed);
    let mut want = vec![
        (me.clone(), 5000, "50".to_owned()),
        (partner.clone(), 3000, "30".to_owned()),
        (carla.clone(), 2000, "20".to_owned()),
    ];
    want.sort();
    assert_eq!(sorted_weights(&listed), want);
    let names: Vec<&str> = listed["split"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["participantName"].as_str())
        .collect();
    assert_eq!(names, vec!["Carla"]);

    let posted = env.post_next(&id, "100.001");
    let entry = id_of(&posted);
    let detail = env.get(&entry);
    assert_eq!(detail["payerMemberId"], json!(me), "{detail}");
    assert_eq!(
        shares(&detail),
        expected(100_001, &[(&me, 5000), (&partner, 3000), (&carla, 2000)])
    );
    // The friend's part sits on my "Por cobrar" in CLP.
    let receivable = env.int(&format!(
        "SELECT count(*) FROM posting p JOIN account a ON a.id = p.account_id \
         WHERE p.entry_id = '{entry}' AND p.deleted = 0 AND a.system_role = 'receivable' \
         AND a.owner_member_id = '{me}' AND a.currency_code = 'CLP' AND p.amount_minor = 20000"
    ));
    assert_eq!(receivable, 1, "friend's part not on my Por cobrar");
}

/// AC2: for any 3-way weights (friend > 0) and any confirmed amount, the posted shares are
/// exact, and the template legs still store direction only (M4/DEC-117).
#[test]
fn ac02_posted_shares_are_exact_for_any_weights_and_amount() {
    let mut env = Env::new("ac02");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let triples: [(i64, i64, i64); 8] = [
        (3334, 3333, 3333),
        (1, 1, 9998),
        (9998, 1, 1),
        (0, 5000, 5000),
        (7001, 2998, 1),
        (4999, 0, 5001),
        (1234, 5678, 3088),
        (6667, 1, 3332),
    ];
    let amounts = [
        "1",
        "2",
        "3",
        "7",
        "999",
        "100.001",
        "1.000.000",
        "123.456.789",
    ];
    let first = env.upsert(bill(
        &card,
        Some(percent(vec![
            valued(m(&me), "40"),
            valued(m(&partner), "40"),
            valued(friend("Dani"), "20"),
        ])),
    ));
    let id = id_of(&first);
    let dani = friend_id(&env.list_rule(&id));
    for (a, b, c) in triples {
        let text = |bp: i64| {
            let (whole, frac) = (bp / 100, bp % 100);
            if frac == 0 {
                whole.to_string()
            } else {
                format!("{whole},{frac:02}")
            }
        };
        env.upsert(with_id(
            bill(
                &card,
                Some(percent(vec![
                    valued(m(&me), &text(a)),
                    valued(m(&partner), &text(b)),
                    valued(p(&dani), &text(c)),
                ])),
            ),
            &id,
        ));
        // DEC-264: weights that are an equal split post as equal parts.
        let floor = 10_000 / 3;
        let equal = [a, b, c].iter().all(|&w| w == floor || w == floor + 1);
        for amount in amounts {
            let total: i64 = amount.replace('.', "").parse().unwrap();
            let people = if equal {
                vec![(me.as_str(), 1), (partner.as_str(), 1), (dani.as_str(), 1)]
            } else {
                vec![(me.as_str(), a), (partner.as_str(), b), (dani.as_str(), c)]
            };
            let want = expected(total, &people);
            let friend_part = want.iter().find(|(w, _)| w == &dani).map_or(0, |(_, a)| *a);
            let members_part: i64 = want
                .iter()
                .filter(|(w, _)| w != &dani)
                .map(|(_, a)| a)
                .sum();
            // N-205: what `tx_create` refuses, a post refuses too, writing nothing: a friend
            // whose part rounds to nothing, or a household that keeps no part.
            // The refusal names the friend's part in the rule's stored split: a member at 0 %
            // holds no row (F31), so the friend may be part 1 or 2.
            let stored = env.list_rule(&id)["split"]["parts"].clone();
            let at = stored
                .as_array()
                .unwrap()
                .iter()
                .position(|q| q["participantId"] == dani.as_str())
                .unwrap();
            let friend_field = format!("split.parts.{at}");
            let refusal = if friend_part == 0 {
                Some((friend_field.as_str(), "externalZero"))
            } else if members_part == 0 {
                Some(("split", "noHouseholdPart"))
            } else {
                None
            };
            if let Some((name, reason)) = refusal {
                let next = env.list_rule(&id)["nextDate"].clone();
                let before = env.state();
                let e = env.err(
                    "recurring_post",
                    json!({ "input": { "ruleId": id, "occurrenceDate": next,
                                       "amount": clp(amount) } }),
                );
                field(&e, ErrorCode::Validation, name, reason);
                assert_eq!(env.state(), before, "a refused post wrote something");
                env.ok(
                    "recurring_skip",
                    json!({ "input": { "ruleId": id, "occurrenceDate": next } }),
                );
                continue;
            }
            let entry = id_of(&env.post_next(&id, amount));
            let got = shares(&env.get(&entry));
            assert_eq!(got.iter().map(|(_, a)| a).sum::<i64>(), total);
            // A member at 0 % may hold a zero share row or none: compare the non-zero ones.
            let got_nonzero: Vec<_> = got.iter().filter(|(_, a)| *a != 0).cloned().collect();
            let want_nonzero: Vec<_> = want.iter().filter(|(_, a)| *a != 0).cloned().collect();
            assert_eq!(
                got_nonzero, want_nonzero,
                "weights {a}/{b}/{c} amount {amount}"
            );
        }
    }
    assert_eq!(template_amounts(&env, &id), vec!["-1", "1"]);
}

/// AC3 (DEC-264): an equal rule stores 3334/3333/3333 payer first, reads back `equal`,
/// and posts as an equal split.
#[test]
fn ac03_an_equal_rule_stores_payer_first_weights_and_posts_equal_parts() {
    let mut env = Env::new("ac03");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    // Paid from the partner's account: the payer (partner) takes the extra basis point.
    let card = env.personal("Su cuenta", &partner, "CLP", "shared_full");
    let rule = env.upsert(bill(
        &card,
        Some(equal(vec![m(&me), m(&partner), friend("Eli")])),
    ));
    let id = id_of(&rule);
    let listed = env.list_rule(&id);
    assert_eq!(listed["split"]["mode"], "equal", "{listed}");
    let eli = friend_id(&listed);
    let bp: Vec<(String, i64)> = sorted_weights(&listed)
        .into_iter()
        .map(|(w, b, _)| (w, b))
        .collect();
    assert_eq!(bp, pairs(&[(&me, 3333), (&partner, 3334), (&eli, 3333)]));
    let entry = id_of(&env.post_next(&id, "1.000.000"));
    let detail = env.get(&entry);
    assert_eq!(
        shares(&detail),
        pairs(&[(&me, 333_333), (&partner, 333_334), (&eli, 333_333)])
    );
    assert_eq!(detail["split"]["mode"], "equal", "{detail}");
    assert_eq!(detail["payerMemberId"], json!(partner));
}

/// AC4: `weightText` parses back to the stored basis points; typed texts read back as typed.
#[test]
fn ac04_weight_text_round_trips() {
    let mut env = Env::new("ac04");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let rule = env.upsert(bill(
        &card,
        Some(percent(vec![
            valued(m(&me), "33,33"),
            valued(m(&partner), "33,33"),
            valued(friend("Fran"), "33,34"),
        ])),
    ));
    let id = id_of(&rule);
    let listed = env.list_rule(&id);
    assert_eq!(listed["split"]["mode"], "percent", "{listed}");
    let mut texts: Vec<String> = weights(&listed).into_iter().map(|(_, _, t)| t).collect();
    texts.sort();
    assert_eq!(texts, vec!["33,33", "33,33", "33,34"]);

    // Two-way splits over a sample of every kind of basis-point value.
    let sample: Vec<i64> = (1..=120)
        .chain((121..9880).step_by(97))
        .chain(9880..=9999)
        .collect();
    for bp in sample {
        let typed = |v: i64| format!("{},{:02}", v / 100, v % 100);
        env.upsert(with_id(
            bill(
                &card,
                Some(percent(vec![
                    valued(m(&me), &typed(bp)),
                    valued(m(&partner), &typed(10_000 - bp)),
                ])),
            ),
            &id,
        ));
        for (_, stored, text) in weights(&env.list_rule(&id)) {
            assert_eq!(
                i64::from(parse_percent_es_cl(&text).unwrap()),
                stored,
                "weightText {text:?} for {stored} bp"
            );
        }
    }
}

/// AC5: an edit replaces the split; omitting it unshares the rule; an unchanged re-save logs
/// no share change.
#[test]
fn ac05_an_edit_replaces_the_split() {
    let mut env = Env::new("ac05");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let three = percent(vec![
        valued(m(&me), "50"),
        valued(m(&partner), "30"),
        valued(friend("Gabi"), "20"),
    ]);
    let id = id_of(&env.upsert(bill(&card, Some(three.clone()))));
    assert_eq!(env.live_rule_shares(&id), 3);

    // Unchanged re-save: no recurring_rule_share change-log row.
    let before = env.share_log_rows();
    env.upsert(with_id(bill(&card, Some(three)), &id));
    assert_eq!(
        env.share_log_rows(),
        before,
        "an unchanged split was re-logged"
    );

    // Drop the friend, change the weights: two live rows, updated in place.
    let kept_ids = env.texts(&format!(
        "SELECT id FROM recurring_rule_share WHERE rule_id = '{id}' AND deleted = 0 \
         AND member_id IS NOT NULL ORDER BY id"
    ));
    env.upsert(with_id(
        bill(
            &card,
            Some(percent(vec![
                valued(m(&me), "60"),
                valued(m(&partner), "40"),
            ])),
        ),
        &id,
    ));
    assert_eq!(env.live_rule_shares(&id), 2);
    let now_ids = env.texts(&format!(
        "SELECT id FROM recurring_rule_share WHERE rule_id = '{id}' AND deleted = 0 ORDER BY id"
    ));
    assert_eq!(now_ids, kept_ids, "kept people were not updated in place");
    let listed = env.list_rule(&id);
    let bp: Vec<(String, i64)> = sorted_weights(&listed)
        .into_iter()
        .map(|(w, b, _)| (w, b))
        .collect();
    assert_eq!(bp, pairs(&[(&me, 6000), (&partner, 4000)]));

    // Omit split: no live share, `split: null`, and the next posting is unshared.
    env.upsert(with_id(bill(&card, None), &id));
    assert_eq!(env.live_rule_shares(&id), 0);
    assert_eq!(env.list_rule(&id)["split"], Value::Null);
    let entry = id_of(&env.post_next(&id, "10.000"));
    assert_eq!(env.get(&entry)["split"], Value::Null);
}

/// AC6: moving the rule to an account in another currency rewrites the shares' currency;
/// moving it to the partner's account keeps the weights and makes the partner the payer.
#[test]
fn ac06_an_account_change_rewrites_currency_and_payer() {
    let mut env = Env::new("ac06");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let clp_card = env.mine("Mi cuenta");
    let usd_card = env.personal("Mi cuenta USD", &me, "USD", "shared_full");
    let theirs = env.personal("Su cuenta", &partner, "CLP", "shared_full");
    let split = percent(vec![valued(m(&me), "70"), valued(m(&partner), "30")]);
    let id = id_of(&env.upsert(bill(&clp_card, Some(split.clone()))));

    env.upsert(with_id(bill(&usd_card, Some(split.clone())), &id));
    let currencies = env.texts(&format!(
        "SELECT DISTINCT currency_code FROM recurring_rule_share \
         WHERE rule_id = '{id}' AND deleted = 0"
    ));
    assert_eq!(currencies, vec!["USD"]);

    env.upsert(with_id(bill(&theirs, Some(split)), &id));
    let currencies = env.texts(&format!(
        "SELECT DISTINCT currency_code FROM recurring_rule_share \
         WHERE rule_id = '{id}' AND deleted = 0"
    ));
    assert_eq!(currencies, vec!["CLP"]);
    let bp: Vec<(String, i64)> = sorted_weights(&env.list_rule(&id))
        .into_iter()
        .map(|(w, b, _)| (w, b))
        .collect();
    assert_eq!(bp, pairs(&[(&me, 7000), (&partner, 3000)]));
    let entry = id_of(&env.post_next(&id, "10.001"));
    let detail = env.get(&entry);
    assert_eq!(detail["payerMemberId"], json!(partner), "{detail}");
    assert_eq!(
        shares(&detail),
        expected(10_001, &[(&partner, 3000), (&me, 7000)])
    );
}

/// AC7: every share write is change-logged at the rule's visibility.
#[test]
fn ac07_share_writes_are_change_logged_at_the_rules_visibility() {
    let mut env = Env::new("ac07");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let private = env.personal("Privada", &me, "CLP", "private");
    let open = env.mine("Abierta");
    let split = percent(vec![valued(m(&me), "50"), valued(m(&partner), "50")]);

    let hidden = id_of(&env.upsert(bill(&private, Some(split.clone()))));
    let shown = id_of(&env.upsert(bill(&open, Some(split.clone()))));
    for (rule, vis) in [(&hidden, "private"), (&shown, "household")] {
        let ids = env.texts(&format!(
            "SELECT id FROM recurring_rule_share WHERE rule_id = '{rule}'"
        ));
        assert_eq!(ids.len(), 2);
        for share in ids {
            let logged = env.texts(&format!(
                "SELECT visibility FROM change_log \
                 WHERE entity = 'recurring_rule_share' AND entity_id = '{share}'"
            ));
            assert!(!logged.is_empty(), "share {share} not logged");
            assert!(logged.iter().all(|v| v == vis), "{share}: {logged:?}");
        }
    }
    // An update and a delete are logged too.
    let before = env.share_log_rows();
    env.upsert(with_id(
        bill(
            &open,
            Some(percent(vec![
                valued(m(&me), "80"),
                valued(m(&partner), "20"),
            ])),
        ),
        &shown,
    ));
    assert!(
        env.share_log_rows() >= before + 2,
        "weight updates not logged"
    );
    let before = env.share_log_rows();
    env.upsert(with_id(bill(&open, None), &shown));
    assert!(
        env.share_log_rows() >= before + 2,
        "share deletes not logged"
    );
}

/// AC8: a split on an income or transfer rule, or on a household account, is refused.
#[test]
fn ac08_income_transfer_and_household_rules_cannot_be_shared() {
    let mut env = Env::new("ac08");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let other = env.personal("Ahorro", &me, "CLP", "shared_full");
    let joint = env.household("Conjunta");
    let split = equal(vec![m(&me), m(&partner)]);
    let before = env.state();

    let mut income = json!({
        "name": "Sueldo", "kind": "income",
        "template": { "type": "income", "accountId": card, "categoryId": salary() },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 25 },
        "startDate": "2026-11-25"
    });
    income["split"] = split.clone();
    let e = env.err("recurring_upsert", json!({ "input": income }));
    field(&e, ErrorCode::Validation, "split", "notAnExpense");

    let mut transfer = json!({
        "name": "Ahorro", "kind": "transfer",
        "template": { "type": "transfer", "fromAccountId": card, "toAccountId": other },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 1 },
        "startDate": "2026-11-01"
    });
    transfer["split"] = split.clone();
    let e = env.err("recurring_upsert", json!({ "input": transfer }));
    field(&e, ErrorCode::Validation, "split", "notAnExpense");

    let e = env.err(
        "recurring_upsert",
        json!({ "input": bill(&joint, Some(split)) }),
    );
    field(&e, ErrorCode::Validation, "split", "householdAccount");
    assert_eq!(env.state(), before, "a refused rule wrote something");
}

/// AC9: malformed weights are refused with K1's keys and write nothing.
#[test]
fn ac09_malformed_weights_are_refused() {
    let mut env = Env::new("ac09");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let before = env.state();
    let cases: Vec<(Value, &str, &str)> = vec![
        (
            percent(vec![valued(m(&me), "50"), valued(m(&partner), "49,99")]),
            "split",
            "percentNotHundred",
        ),
        (equal(vec![m(&me)]), "split", "noSecondPerson"),
        (
            equal(vec![friend("Hugo"), friend("Ines")]),
            "split",
            "noMember",
        ),
        (
            percent(vec![
                valued(m(&me), "50"),
                valued(m(&partner), "50"),
                valued(friend("Juan"), "0"),
            ]),
            "split.parts.2",
            "externalZero",
        ),
        (
            equal(vec![m(&me), m(unknown())]),
            "split.parts.1",
            "unknownMember",
        ),
        (
            equal(vec![m(&me), p(unknown())]),
            "split.parts.1",
            "unknownParticipant",
        ),
        (
            percent(vec![valued(m(&me), "cincuenta"), valued(m(&partner), "50")]),
            "split.parts.0",
            "invalidPercent",
        ),
    ];
    for (split, name, reason) in cases {
        let e = env.err(
            "recurring_upsert",
            json!({ "input": bill(&card, Some(split.clone())) }),
        );
        field(&e, ErrorCode::Validation, name, reason);
        assert_eq!(env.state(), before, "{split} wrote something");
    }
}

/// AC10 (N-204): Montos fijos on a rule is refused (`fixedNotAllowed`), writing nothing.
#[test]
fn ac10_fixed_mode_is_refused_on_a_rule() {
    let mut env = Env::new("ac10");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let before = env.state();
    let e = env.err(
        "recurring_upsert",
        json!({ "input": bill(&card, Some(fixed(vec![
            valued(m(&me), "5.000"), valued(m(&partner), "5.000")
        ]))) }),
    );
    field(&e, ErrorCode::Validation, "split", "fixedNotAllowed");
    assert_eq!(env.state(), before);
}

/// AC11: a shared rule whose account moved to Hogar answers K1's refusal on post and
/// writes nothing (no entry, next date unchanged).
#[test]
fn ac11_post_is_refused_when_the_account_no_longer_qualifies() {
    let mut env = Env::new("ac11");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let id = id_of(&env.upsert(bill(&card, Some(equal(vec![m(&me), m(&partner)])))));
    env.ok(
        "account_update",
        json!({ "id": card, "input": { "name": "Mi cuenta", "kind": "checking",
                                        "currency": "CLP", "scope": "household" } }),
    );
    let next = env.list_rule(&id)["nextDate"].clone();
    let before = env.state();
    let e = env.err(
        "recurring_post",
        json!({ "input": { "ruleId": id, "occurrenceDate": next, "amount": clp("10.000") } }),
    );
    field(&e, ErrorCode::Validation, "split", "householdAccount");
    assert_eq!(env.state(), before, "a refused post wrote something");
    assert_eq!(env.list_rule(&id)["nextDate"], next);
}

/// AC12: linking an entry to a shared rule keeps the entry's own split; editing or deleting
/// the rule never changes entries already posted.
#[test]
fn ac12_link_edit_and_delete_leave_posted_entries_alone() {
    let mut env = Env::new("ac12");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let id = id_of(&env.upsert(bill(&card, Some(equal(vec![m(&me), m(&partner)])))));

    // Link: an existing 60/40 entry stays 60/40.
    let typed = json!({
        "type": "expense", "accountId": card, "categoryId": rent(),
        "amount": clp("10.000"), "date": "2026-11-05", "description": "Arriendo",
        "split": percent(vec![valued(m(&me), "60"), valued(m(&partner), "40")])
    });
    let linked = id_of(&env.ok("tx_create", json!({ "input": typed })));
    env.ok(
        "recurring_link",
        json!({ "input": { "ruleId": id, "occurrenceDate": "2026-11-05", "entryId": linked } }),
    );
    assert_eq!(
        shares(&env.get(&linked)),
        pairs(&[(&me, 6000), (&partner, 4000)])
    );

    // Post one occurrence, then edit and delete the rule: the posted entry keeps its shares.
    let posted = id_of(&env.post_next(&id, "20.000"));
    let before = shares(&env.get(&posted));
    assert_eq!(before, pairs(&[(&me, 10_000), (&partner, 10_000)]));
    env.upsert(with_id(
        bill(
            &card,
            Some(percent(vec![
                valued(m(&me), "90"),
                valued(m(&partner), "10"),
            ])),
        ),
        &id,
    ));
    assert_eq!(shares(&env.get(&posted)), before);
    env.ok("recurring_delete", json!({ "id": id }));
    assert_eq!(shares(&env.get(&posted)), before);
    assert_eq!(
        shares(&env.get(&linked)),
        pairs(&[(&me, 6000), (&partner, 4000)])
    );
}

/// Captures every event at `info` and above that `f` emits (as in `household_commands.rs`).
fn info_log(f: impl FnOnce() + Send) -> String {
    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    static LOG: OnceLock<Buf> = OnceLock::new();
    let buf = LOG.get_or_init(|| {
        let buf = Buf::default();
        let writer = buf.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_thread_names(true)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        buf
    });
    const THREAD: &str = "r1-info-capture";
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name(THREAD.into())
            .spawn_scoped(s, f)
            .unwrap()
            .join()
            .unwrap();
    });
    let bytes = buf.0.lock().unwrap().clone();
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .filter(|l| l.contains(THREAD))
        .collect::<Vec<_>>()
        .join("\n")
}

/// AC13: saving and posting a shared rule logs no amount, weight, description or name at
/// `info`, and errors carry none.
#[test]
fn ac13_names_weights_and_amounts_are_never_logged() {
    let mut env = Env::new("ac13");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let mut errors = Vec::new();
    let out = info_log(|| {
        let mut input = bill(
            &card,
            Some(percent(vec![
                valued(m(&me), "41,17"),
                valued(m(&partner), "38,83"),
                valued(friend("NOMBRE-AMIGA"), "20"),
            ])),
        );
        input["description"] = json!("DESCRIPCION-SECRETA");
        let id = id_of(&env.upsert(input));
        env.post_next(&id, "45.991");
        errors.push(env.err(
            "recurring_upsert",
            json!({ "input": bill(&card, Some(percent(vec![
                valued(m(&me), "77,77"), valued(friend("NOMBRE-MAL"), "11,11")
            ]))) }),
        ));
    });
    for secret in [
        "NOMBRE-AMIGA",
        "NOMBRE-MAL",
        "DESCRIPCION-SECRETA",
        "45.991",
        "45991",
        "41,17",
        "4117",
        "38,83",
        "3883",
        "77,77",
        "7777",
    ] {
        assert!(!out.contains(secret), "{secret} logged at info:\n{out}");
        for e in &errors {
            assert!(!e.message.contains(secret), "{secret} in error: {e}");
        }
    }
    assert!(!errors.is_empty());
}

/// AC14: `recurring_upsert` with `split` is implemented (no `NOT_IMPLEMENTED`).
#[test]
fn ac14_recurring_upsert_with_split_is_implemented() {
    let mut env = Env::new("ac14");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let answer = env.call(
        "recurring_upsert",
        json!({ "input": bill(&card, Some(equal(vec![m(&me), m(&partner)]))) }),
    );
    match answer {
        Ok(rule) => assert_ne!(rule["split"], Value::Null, "{rule}"),
        Err(e) => panic!("recurring_upsert with split failed: {e} {:?}", e.fields),
    }
}

// ---------- Iteration 1 remediation (ledger slices) ----------

/// The share rows of `rule`, deleted ones included: `(id, deleted)` in id order.
fn rule_share_rows(env: &Env, rule: &str) -> Vec<(String, String)> {
    env.texts(&format!(
        "SELECT id || '|' || deleted FROM recurring_rule_share WHERE rule_id = '{rule}' ORDER BY id"
    ))
    .into_iter()
    .map(|r| {
        let (id, deleted) = r.split_once('|').unwrap();
        (id.to_owned(), deleted.to_owned())
    })
    .collect()
}
/// The visibilities `change_log` holds for one share row.
fn logged_visibility(env: &Env, share: &str) -> Vec<String> {
    env.texts(&format!(
        "SELECT visibility FROM change_log WHERE entity = 'recurring_rule_share' \
         AND entity_id = '{share}' ORDER BY rowid"
    ))
}

/// F2: an edit that adds a person inserts their row; the weights still sum to 10 000 bp.
#[test]
fn f2_an_edit_that_adds_a_person_inserts_their_row() {
    let mut env = Env::new("f2");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let two = percent(vec![valued(m(&me), "60"), valued(m(&partner), "40")]);
    let id = id_of(&env.upsert(bill(&card, Some(two))));
    assert_eq!(env.live_rule_shares(&id), 2);
    let listed = env.upsert(with_id(
        bill(
            &card,
            Some(percent(vec![
                valued(m(&me), "50"),
                valued(m(&partner), "30"),
                valued(friend("Hugo"), "20"),
            ])),
        ),
        &id,
    ));
    assert_eq!(env.live_rule_shares(&id), 3);
    let stored = env.int(&format!(
        "SELECT sum(amount_minor) FROM recurring_rule_share WHERE rule_id = '{id}' AND deleted = 0"
    ));
    assert_eq!(stored, 10_000);
    let hugo = friend_id(&listed);
    let bp: Vec<(String, i64)> = sorted_weights(&env.list_rule(&id))
        .into_iter()
        .map(|(w, b, _)| (w, b))
        .collect();
    assert_eq!(bp, pairs(&[(&me, 5000), (&partner, 3000), (&hugo, 2000)]));
}

/// F9: a person removed from the split is tombstoned and its delete is change-logged.
#[test]
fn f9_a_removed_person_is_tombstoned_and_logged() {
    let mut env = Env::new("f9");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let three = percent(vec![
        valued(m(&me), "50"),
        valued(m(&partner), "30"),
        valued(friend("Gabi"), "20"),
    ]);
    let rule = env.upsert(bill(&card, Some(three)));
    let id = id_of(&rule);
    let gabi = friend_id(&rule);
    let share = env.texts(&format!(
        "SELECT id FROM recurring_rule_share WHERE rule_id = '{id}' AND participant_id = '{gabi}'"
    ));
    let share = share.first().unwrap().clone();
    let logged_before = logged_visibility(&env, &share).len();
    env.upsert(with_id(
        bill(
            &card,
            Some(percent(vec![
                valued(m(&me), "60"),
                valued(m(&partner), "40"),
            ])),
        ),
        &id,
    ));
    let rows = rule_share_rows(&env, &id);
    assert!(rows.contains(&(share.clone(), "1".into())), "{rows:?}");
    assert_eq!(logged_visibility(&env, &share).len(), logged_before + 1);
}

/// F3: deleting a shared rule tombstones every share row and logs each delete.
#[test]
fn f3_deleting_a_rule_tombstones_its_shares() {
    let mut env = Env::new("f3");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let id = id_of(&env.upsert(bill(&card, Some(equal(vec![m(&me), m(&partner)])))));
    let before: Vec<usize> = rule_share_rows(&env, &id)
        .iter()
        .map(|(s, _)| logged_visibility(&env, s).len())
        .collect();
    env.ok("recurring_delete", json!({ "id": id }));
    let rows = rule_share_rows(&env, &id);
    assert_eq!(rows.len(), 2);
    for ((share, deleted), n) in rows.iter().zip(before) {
        assert_eq!(deleted, "1", "share {share} still live");
        assert_eq!(logged_visibility(&env, share).len(), n + 1, "{share}");
    }
}

/// F6: a private rule's share updates and deletes are logged `private`; a household rule's
/// `household`.
#[test]
fn f6_share_updates_and_deletes_are_logged_at_the_rules_visibility() {
    let mut env = Env::new("f6");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let private = env.personal("Privada", &me, "CLP", "private");
    let open = env.mine("Abierta");
    let split = |a: &str, b: &str| percent(vec![valued(m(&me), a), valued(m(&partner), b)]);
    for (account, vis) in [(&private, "private"), (&open, "household")] {
        let id = id_of(&env.upsert(bill(account, Some(split("50", "50")))));
        env.upsert(with_id(bill(account, Some(split("80", "20"))), &id));
        env.upsert(with_id(bill(account, None), &id));
        let rows = rule_share_rows(&env, &id);
        assert_eq!(rows.len(), 2);
        for (share, _) in rows {
            let logged = logged_visibility(&env, &share);
            // insert, weight update, delete
            assert!(logged.len() >= 3, "{share}: {logged:?}");
            assert!(logged.iter().all(|v| v == vis), "{share}: {logged:?}");
        }
    }
}

/// F7: an equal rule reads back `equal` whatever order its rows were stored in: six people,
/// a member dropped and added back (stored last, split second).
#[test]
fn f7_an_equal_rule_stays_equal_after_a_member_is_dropped_and_added_back() {
    let mut env = Env::new("f7");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let names = ["Fa", "Fb", "Fc", "Fd"];
    let mut parts = vec![m(&me), m(&partner)];
    parts.extend(names.iter().map(|n| friend(n)));
    let rule = env.upsert(bill(&card, Some(equal(parts))));
    let id = id_of(&rule);
    assert_eq!(rule["split"]["mode"], "equal", "{rule}");
    let friends: Vec<String> = rule["split"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["participantId"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(friends.len(), 4);
    let without: Vec<Value> = std::iter::once(m(&me))
        .chain(friends.iter().map(|f| p(f)))
        .collect();
    env.upsert(with_id(bill(&card, Some(equal(without))), &id));
    let back: Vec<Value> = [m(&me), m(&partner)]
        .into_iter()
        .chain(friends.iter().map(|f| p(f)))
        .collect();
    let listed = env.upsert(with_id(bill(&card, Some(equal(back))), &id));
    assert_eq!(listed["split"]["mode"], "equal", "{listed}");
    assert_eq!(env.list_rule(&id)["split"]["mode"], "equal");
}

/// F16 (core side): a percent rule may give a member 0 %, which the editor sends for a member
/// the stored weights leave out; the weights read back unchanged.
#[test]
fn f16_a_member_at_zero_percent_is_accepted() {
    let mut env = Env::new("f16");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let rule = env.upsert(bill(
        &card,
        Some(percent(vec![
            valued(m(&me), "80"),
            valued(m(&partner), "0"),
            valued(friend("Javi"), "20"),
        ])),
    ));
    let javi = friend_id(&rule);
    let bp: Vec<(String, i64)> = sorted_weights(&env.list_rule(&id_of(&rule)))
        .into_iter()
        .map(|(w, b, _)| (w, b))
        .filter(|(_, b)| *b > 0)
        .collect();
    assert_eq!(bp, pairs(&[(&me, 8000), (&javi, 2000)]));
}

/// F13: a save and a post with a split log no member display name at `info`.
#[test]
fn f13_member_names_are_never_logged() {
    let mut env = Env::new("f13");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    env.ok(
        "member_update",
        json!({ "input": { "id": me, "displayName": "MIEMBRO-UNO" } }),
    );
    env.ok(
        "member_update",
        json!({ "input": { "id": partner, "displayName": "MIEMBRO-DOS" } }),
    );
    let card = env.mine("Mi cuenta");
    let out = info_log(|| {
        let id = id_of(&env.upsert(bill(&card, Some(equal(vec![m(&me), m(&partner)])))));
        env.post_next(&id, "12.345");
        let _ = env.call(
            "recurring_upsert",
            json!({ "input": bill(&card, Some(percent(vec![valued(m(&me), "70")]))) }),
        );
    });
    for secret in ["MIEMBRO-UNO", "MIEMBRO-DOS"] {
        assert!(!out.contains(secret), "{secret} logged at info:\n{out}");
    }
}

/// F31: a member who holds no part of a percent rule (one who joined later) reopens at "0";
/// re-saving the rule unchanged writes no share row and logs nothing, and the weights read
/// back the same.
#[test]
fn f31_an_unchanged_save_with_a_member_at_zero_writes_nothing() {
    let mut env = Env::new("f31");
    let (me, partner) = (env.me.clone(), env.partner.clone());
    let card = env.mine("Mi cuenta");
    let rule = env.upsert(bill(
        &card,
        Some(percent(vec![
            valued(m(&me), "80"),
            valued(friend("Lola"), "20"),
        ])),
    ));
    let (id, lola) = (id_of(&rule), friend_id(&rule));
    let (rows, logged) = (env.live_rule_shares(&id), env.share_log_rows());
    let resaved = env.upsert(with_id(
        bill(
            &card,
            Some(percent(vec![
                valued(m(&me), "80"),
                valued(m(&partner), "0"),
                valued(p(&lola), "20"),
            ])),
        ),
        &id,
    ));
    assert_eq!(env.live_rule_shares(&id), rows);
    assert_eq!(
        env.share_log_rows(),
        logged,
        "an unchanged save logged a share write"
    );
    assert_eq!(resaved["split"], rule["split"]);
}
