use super::*;
use crate::parse::{parse_markdown, role_for};

fn goals() -> Vec<Goal> {
    parse(
        "GOALS.md",
        "| ID | Outcome | Success check |\n|--|--|--|\n| G1 | Starts **fast** | under 1 s |\n| G2 | Private | |\n| | No id | x |\n",
    )
}

fn none() -> BTreeMap<String, Planned> {
    BTreeMap::new()
}

fn items(md: &str) -> Vec<Item> {
    let mut v = parse_markdown("ROADMAP.md", md, &role_for("ROADMAP.md").unwrap());
    for (n, i) in v.iter_mut().enumerate() {
        i.id = format!("i{n}");
    }
    v
}

#[test]
fn goals_come_from_a_table_or_a_list_and_need_an_id() {
    let g = goals();
    assert_eq!(g.len(), 2);
    assert_eq!(
        (
            g[0].id.as_str(),
            g[0].text.as_str(),
            g[0].check.as_deref(),
            g[0].line
        ),
        ("G1", "Starts fast", Some("under 1 s"), 3)
    );
    assert_eq!(g[1].check, None);
    let l = parse("GOALS.md", "# Goals\n- **G1**: Starts fast. Success check: under 1 s\n- [ ] G2 Private; **Done when:** no server\n- [-] G3 Old\n- prose\n- G1 again\n");
    let got: Vec<_> = l
        .iter()
        .map(|g| (g.id.as_str(), g.text.as_str(), g.check.as_deref()))
        .collect();
    assert_eq!(
        got,
        [
            ("G1", "Starts fast", Some("under 1 s")),
            ("G2", "Private", Some("no server"))
        ]
    );
}

#[test]
fn items_cite_a_goal_by_its_id_as_a_whole_word() {
    let it = items("- [x] Cache (G1)\n- [ ] Lock files for G1, G2.\n- [ ] G12 and G1-b and x/G2\n- [ ] Other\n- [ ] A1 Named, goal G2\n");
    let g = tie(goals(), &it, &none());
    assert_eq!(g.cited["i0"], ["G1"]);
    assert_eq!(g.cited["i1"], ["G1", "G2"]);
    assert!(!g.cited.contains_key("i2") && !g.cited.contains_key("i3"));
    assert_eq!(g.cited["i4"], ["G2"]);
}

#[test]
fn a_goal_that_does_not_exist_is_reported_and_other_ids_are_not() {
    let g = tie(
        goals(),
        &items("- [ ] A1 For G9\n- [ ] A2 After A1, AO5 and P1\n- [ ] A3 goal X7\n"),
        &none(),
    );
    let u: Vec<_> = g
        .unknown
        .iter()
        .map(|u| (u.item.as_str(), u.goal.as_str()))
        .collect();
    assert_eq!(u, [("i0", "G9"), ("i2", "X7")]);
    // rows numbered like the goals: only a row that says "goal" can be wrong about one
    let g = tie(
        goals(),
        &items("- [ ] G7 Row for G9\n- [ ] G8 After G7, goal G5\n"),
        &none(),
    );
    let u: Vec<_> = g.unknown.iter().map(|u| u.goal.as_str()).collect();
    assert_eq!(u, ["G5"]);
}

#[test]
fn a_project_without_goals_has_nothing_to_say() {
    assert_eq!(
        tie(vec![], &items("- [ ] A1 goal G9\n"), &none()),
        Goals::default()
    );
}

#[test]
fn a_long_row_is_read_to_its_end() {
    let g = tie(
        goals(),
        &items(&format!("- [ ] {} G2\n", "word ".repeat(80))),
        &none(),
    );
    assert_eq!(g.cited["i0"], ["G2"]);
}

#[test]
fn a_goal_column_beside_an_outcome_holds_the_ids() {
    let g = parse(
        "GOALS.md",
        "| Goal | Outcome | Success check |\n|--|--|--|\n| G1 | Opens fast | under 1 s |\n",
    );
    assert_eq!((g[0].id.as_str(), g[0].text.as_str()), ("G1", "Opens fast"));
    let g = parse("GOALS.md", "| ID | Goal |\n|--|--|\n| G1 | Opens fast |\n");
    assert_eq!((g[0].id.as_str(), g[0].text.as_str()), ("G1", "Opens fast"));
}

#[test]
fn a_check_word_inside_the_outcome_does_not_cut_it() {
    let g = parse("GOALS.md", "- G1 Pass the security check: no findings\n- G2 Add a health check: all services. Success check: green for a week\n- G3 Fast. Check: under 1 s\n- G4 Fast **Check:** under 1 s\n");
    let got: Vec<_> = g
        .iter()
        .map(|g| (g.text.as_str(), g.check.as_deref()))
        .collect();
    assert_eq!(
        got,
        [
            ("Pass the security check: no findings", None),
            ("Add a health check: all services", Some("green for a week")),
            ("Fast", Some("under 1 s")),
            ("Fast", Some("under 1 s")),
        ]
    );
}

#[test]
fn a_hand_off_has_the_same_goals_as_the_page() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let long = "word ".repeat(60);
    std::fs::write(root.join("GOALS.md"), "- G1 One\n- G2 Two\n- G12 Twelve\n").unwrap();
    std::fs::write(
        root.join("ROADMAP.md"),
        format!("- [ ] A7 {long}(G2)\n- [ ] G1 Add login (G12)\n"),
    )
    .unwrap();
    let rows = crate::scan::task_rows(root);
    let approved = |i: &Item| crate::handoff::ApprovedItem {
        id: i.id.clone(),
        text: i.text.clone(),
        hash: i.hash.clone(),
        file: i.file.clone(),
        line: i.line,
        section: String::new(),
        done_when: None,
        bare: None,
    };
    let ids = |items: &[crate::handoff::ApprovedItem]| {
        of_items(root, items)
            .into_iter()
            .map(|g| g.id)
            .collect::<Vec<_>>()
    };
    assert!(!rows[0].text.contains("G2"), "the row was shortened");
    assert_eq!(ids(&[approved(&rows[0])]), ["G2"]);
    assert_eq!(ids(&[approved(&rows[1])]), ["G12"], "its own id is no goal");
    // a row that is gone, cut inside an id
    let mut gone = approved(&rows[0]);
    (gone.hash, gone.text) = ("x".into(), "A7 for G1…".into());
    assert!(ids(&[gone]).is_empty());
}

#[test]
fn a_goal_column_ties_an_item_wherever_it_stands() {
    let t = tempfile::tempdir().unwrap();
    let write = |f: &str, s: &str| std::fs::write(t.path().join(f), s).unwrap();
    write("GOALS.md", "- G1 Fast\n- G2 Private\n");
    write("ROADMAP.md", "# Roadmap\n| Task | Goal | Notes | Owner | Status |\n|---|---|---|---|---|\n| Shed | G2 | dry | Bo | todo |\n| Door | G1, G9 | wide | Bo | todo |\n\n- [ ] Lamp (goal: G1)\n");
    let mut rows = crate::scan::task_rows(t.path());
    for (n, i) in rows.iter_mut().enumerate() {
        i.id = format!("i{n}");
    }
    assert_eq!(rows[0].title(), "Shed — dry");
    let planned = crate::planning::read(t.path(), &rows).planned;
    let g = tie(read(t.path()), &rows, &planned);
    let cited: Vec<_> = g.cited.values().map(|v| v.join(" ")).collect();
    assert_eq!(cited, ["G2", "G1", "G1"]);
    assert_eq!((g.unknown.len(), g.unknown[0].goal.as_str()), (1, "G9"));
    // words of a goal are no ids that are missing
    let text = "# Roadmap\n| Task | Goal | Status |\n|---|---|---|\n| Audit log | Pass SOC2 by Q3 | todo |\n";
    let role = crate::parse::role_for("ROADMAP.md").unwrap();
    let words = crate::parse::parse_markdown("ROADMAP.md", text, &role);
    let said = crate::planning::read_from(&words, |_| Some(text.to_string())).planned;
    assert!(tie(read(t.path()), &words, &said).unknown.is_empty());
    // and the hand-off of an approved item has its goal
    let approved = crate::handoff::ApprovedItem {
        id: rows[0].id.clone(),
        text: rows[0].text.clone(),
        hash: rows[0].hash.clone(),
        file: rows[0].file.clone(),
        line: rows[0].line,
        section: String::new(),
        done_when: None,
        bare: rows[0].bare.clone(),
    };
    let goals = of_items(t.path(), std::slice::from_ref(&approved));
    assert_eq!((goals.len(), goals[0].id.as_str()), (1, "G2"));
    // of rows that begin alike, the one with its title
    let head = "# Roadmap\n| Priority | Value | Task | Goal | Status |\n|---|---|---|---|---|\n";
    write(
        "ROADMAP.md",
        &format!("{head}| P1 | high | Shed | G1 | todo |\n| P1 | high | Door | G2 | todo |\n"),
    );
    let door = crate::scan::task_rows(t.path()).remove(1);
    let moved = crate::handoff::ApprovedItem {
        text: door.text.clone(),
        hash: door.hash.clone(),
        line: door.line - 1,
        bare: door.bare.clone(),
        ..approved.clone()
    };
    assert_eq!(of_items(t.path(), &[moved])[0].id, "G2");
    // also when the row is gone
    let gone = crate::handoff::ApprovedItem {
        text: "Shed — G2".into(),
        hash: "0".into(),
        bare: Some("Shed".into()),
        ..approved
    };
    assert_eq!(of_items(t.path(), &[gone])[0].id, "G2");
    // two ids with a slash between them are two
    let text = "# Roadmap\n- [ ] Door (goal: G1/G2)\n";
    let rows = crate::parse::parse_markdown("ROADMAP.md", text, &role);
    let said = crate::planning::read_from(&rows, |_| Some(text.to_string())).planned;
    assert_eq!(
        tie(read(t.path()), &rows, &said).cited[&rows[0].id],
        ["G1", "G2"]
    );
}

#[test]
fn a_goal_column_in_front_is_the_id_of_the_row_and_an_id_like_the_goals_loses_none() {
    let role = crate::parse::role_for("ROADMAP.md").unwrap();
    let read = |text: &str| {
        let mut rows = crate::parse::parse_markdown("ROADMAP.md", text, &role);
        for (n, i) in rows.iter_mut().enumerate() {
            i.id = format!("i{n}");
        }
        rows
    };
    let rows = read("# Roadmap\n| Goal | Description | Status |\n|---|---|---|\n| G1 | Open fast | todo |\n| G2 | Private, depends on G1 | todo |\n");
    assert_eq!(rows[0].row_id.as_deref(), Some("G1"));
    let first = crate::queue::unfinished_dependency(&rows, &rows[1]);
    assert_eq!(first.map(|i| i.id.as_str()), Some("i0"));

    let text =
        "# Roadmap\n| ID | Task | Goal | Status |\n|---|---|---|---|\n| G1 | Shed | G1 | todo |\n";
    let rows = read(text);
    let planned = crate::planning::read_from(&rows, |_| Some(text.to_string())).planned;
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("GOALS.md"), "- G1 Fast\n").unwrap();
    assert_eq!(
        tie(super::read(t.path()), &rows, &planned).cited["i0"],
        ["G1"]
    );
}
