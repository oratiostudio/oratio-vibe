use super::*;

fn dec(md: &str) -> Vec<LogEntry> {
    parse("DECISIONS.md", md, LogKind::Decision)
}

fn risk(md: &str) -> Vec<LogEntry> {
    parse("RISKS.md", md, LogKind::Risk)
}

fn s(o: &Option<String>) -> &str {
    o.as_deref().unwrap_or("(none)")
}

#[test]
fn a_full_table_gives_every_field_and_closed_rows_stay() {
    let e = dec("# Decisions\n\n| ID | Date | Question | Decision | Decided by | Status | Item |\n|---|---|---|---|---|---|---|\n\
        | Q1 | 2026-03-01 | Which **database**? | SQLite | the owner | decided | AO5, #12 |\n\
        | Q2 | | Which host? | | | open | |\n\
        | Q3 | 2026-01-05 | Use X? | yes | sam | superseded by Q1 | |\n");
    assert_eq!(e.len(), 3);
    assert_eq!(
        (
            s(&e[0].row_id),
            s(&e[0].date),
            e[0].text.as_str(),
            s(&e[0].answer),
            s(&e[0].by)
        ),
        ("Q1", "2026-03-01", "Which database?", "SQLite", "the owner")
    );
    assert_eq!(
        (e[0].items.as_slice(), e[0].line),
        (["AO5".to_string(), "#12".into()].as_slice(), 5)
    );
    assert_eq!((&e[1].date, &e[1].answer, &e[1].by), (&None, &None, &None));
    let states: Vec<_> = e.iter().map(|x| x.state).collect();
    assert_eq!(
        states,
        [LogState::Closed, LogState::Open, LogState::Withdrawn]
    );
}

#[test]
fn risks_have_the_same_shape_and_stay_open_until_said_otherwise() {
    let e = risk("| Risk | Mitigation | Owner | Status |\n|--|--|--|--|\n| Token leaks | Keychain | sam | mitigated |\n| Costs grow | Limits | | watching |\n");
    assert_eq!(
        (s(&e[0].answer), s(&e[0].by), e[0].state),
        ("Keychain", "sam", LogState::Closed)
    );
    assert_eq!(e[1].state, LogState::Open);
    let e = risk("| Risk | Mitigation |\n|--|--|\n| Costs grow | Limits |\n");
    assert_eq!(
        e[0].state,
        LogState::Open,
        "a mitigation alone does not end a risk"
    );
    let e = dec("| Question | Answer |\n|--|--|\n| A? | yes |\n| B? | TBD |\n");
    assert_eq!(
        (e[0].state, e[1].state, &e[1].answer),
        (LogState::Closed, LogState::Open, &None)
    );
}

#[test]
fn list_rows_give_the_decider_and_the_date_when_they_are_written() {
    let e = dec("## Decisions\n\
        - [x] Q5 Decide the audience: solo or lead (design 9.2), decided by the owner on 2026-12-15: solo owner, no store\n\
        - [ ] Q6 Decide the price; recommendation: free\n\
        - [-] Q7 Old idea\n\
        - 2026-02-03: Use Rust\n\
        - Use Tauri, decided on 2026-02-04\n");
    let got: Vec<_> = e
        .iter()
        .map(|x| (x.text.as_str(), s(&x.date), s(&x.by), s(&x.answer), x.state))
        .collect();
    assert_eq!(
        got,
        [
            (
                "Q5 Decide the audience: solo or lead (design 9.2)",
                "2026-12-15",
                "the owner",
                "solo owner, no store",
                LogState::Closed
            ),
            (
                "Q6 Decide the price; recommendation: free",
                "(none)",
                "(none)",
                "(none)",
                LogState::Open
            ),
            (
                "Q7 Old idea",
                "(none)",
                "(none)",
                "(none)",
                LogState::Withdrawn
            ),
            (
                "Use Rust",
                "2026-02-03",
                "(none)",
                "(none)",
                LogState::Closed
            ),
            (
                "Use Tauri",
                "2026-02-04",
                "(none)",
                "(none)",
                LogState::Closed
            ),
        ]
    );
}

#[test]
fn a_table_or_dated_list_of_decisions_with_no_status_holds_decisions_that_were_taken() {
    let e = dec("| Date | Decision | Why |\n|--|--|--|\n| 2026-03-01 | Use Rust | speed |\n");
    assert_eq!(e[0].state, LogState::Closed);
    let e = dec("| Decision | Answer |\n|--|--|\n| Which host | |\n");
    assert_eq!(e[0].state, LogState::Open);
    assert_eq!(dec("- 2026-03-01: Which host?\n")[0].state, LogState::Open);
    assert_eq!(risk("- 2026-03-01: Costs grow\n")[0].state, LogState::Open);
}

#[test]
fn one_column_can_hold_the_decision_and_its_date() {
    let e = dec("| New id | Question | Decision, status and date |\n|--|--|--|\n| Q1 | Host? | Ours, decided 2026-03-01 |\n| Q2 | Name? | |\n");
    assert_eq!(
        (s(&e[0].row_id), s(&e[0].date), e[0].state),
        ("Q1", "2026-03-01", LogState::Closed)
    );
    assert_eq!((e[1].state, &e[1].date), (LogState::Open, &None));
}

#[test]
fn words_that_only_look_like_a_decision_do_not_make_one() {
    let e = dec(
        "- [ ] Pricing: to be decided on 2027-01-15\n- [ ] Name, not yet decided on 2026-01-01\n",
    );
    assert_eq!(
        (e[0].text.as_str(), e[0].state, &e[0].date),
        (
            "Pricing: to be decided on 2027-01-15",
            LogState::Open,
            &None
        )
    );
    assert_eq!((e[1].state, &e[1].date), (LogState::Open, &None));
    assert!(dec("- Pricing: to be decided on 2027-01-15\n").is_empty());
    let e = dec("| Question | Raised by | Status |\n|--|--|--|\n| A? | sam | No decision yet |\n| B? | | Deprecated |\n| C? | | No |\n");
    assert_eq!(
        e.iter().map(|x| x.state).collect::<Vec<_>>(),
        [LogState::Open, LogState::Withdrawn, LogState::Closed]
    );
    assert_eq!(e[0].by, None, "who asks does not decide");
    let e = dec("- **2026-03-01**: Use Rust\n- **2026-03-02:** Use Tauri\n");
    assert_eq!(
        e.iter()
            .map(|x| (x.text.as_str(), s(&x.date)))
            .collect::<Vec<_>>(),
        [("Use Rust", "2026-03-01"), ("Use Tauri", "2026-03-02")]
    );
}

#[test]
fn what_is_no_log_row_is_left_out() {
    let e = dec("Intro\n\n| Name | Size |\n|--|--|\n| a | 2 |\n\n```\n- [ ] in code\n```\n<!--\n- [ ] in a comment\n-->\n- [ ] real\n");
    assert_eq!(
        e.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(),
        ["real"]
    );
    let e = dec("| Question | Answer |\n|--|--|\n| a \\| b? | yes |\n");
    assert_eq!((e[0].text.as_str(), s(&e[0].answer)), ("a | b?", "yes"));
    // a stray pipe: which cell is which cannot be told
    assert!(dec("| Question | Status |\n|--|--|\n| a | b | done |\n").is_empty());
    // what explains a decision under its heading is not another decision
    assert!(dec("## D1. Use Rust\n\n- It is fast\n- It is safe\n1. First step\n").is_empty());
    let e = dec(
        "| # | Decision | Recommendation in one line |\n|--|--|--|\n| D1 | Which host | ours |\n",
    );
    assert_eq!((s(&e[0].row_id), e[0].state), ("D1", LogState::Open));
    assert!(
        dec("| Question | Date | Status |\n|--|--|--|\n| a? | 2026-13-40 | open |\n")[0]
            .date
            .is_none()
    );
    assert_eq!(dec(&"- [ ] x\n".repeat(MAX_ENTRIES + 9)).len(), MAX_ENTRIES);
}
