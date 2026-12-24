use super::*;
use crate::parse::{parse_markdown, role_for};

fn goals() -> Vec<Goal> {
    parse(
        "GOALS.md",
        "| ID | Outcome | Success check |\n|--|--|--|\n| G1 | Starts **fast** | under 1 s |\n| G2 | Private | |\n| | No id | x |\n",
    )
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
    let g = tie(goals(), &it);
    assert_eq!(g.cited["i0"], ["G1"]);
    assert_eq!(g.cited["i1"], ["G1", "G2"]);
    assert!(!g.cited.contains_key("i2") && !g.cited.contains_key("i3"));
    assert_eq!(g.cited["i4"], ["G2"]);
    assert_eq!(cited_in("for G2 and G1", &goals()), ["G1", "G2"]);
}

#[test]
fn a_goal_that_does_not_exist_is_reported_and_other_ids_are_not() {
    let g = tie(
        goals(),
        &items("- [ ] A1 For G9\n- [ ] A2 After A1, AO5 and P1\n- [ ] A3 goal X7\n"),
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
    );
    let u: Vec<_> = g.unknown.iter().map(|u| u.goal.as_str()).collect();
    assert_eq!(u, ["G5"]);
}

#[test]
fn a_project_without_goals_has_nothing_to_say() {
    assert_eq!(tie(vec![], &items("- [ ] A1 goal G9\n")), Goals::default());
}

#[test]
fn a_long_row_is_read_to_its_end() {
    let g = tie(
        goals(),
        &items(&format!("- [ ] {} G2\n", "word ".repeat(80))),
    );
    assert_eq!(g.cited["i0"], ["G2"]);
}
