use super::*;
use crate::model::Project;
use crate::parse::{parse_markdown, FileRole};
use crate::queue::build_queue;

fn read(text: &str) -> Vec<Item> {
    let role = FileRole {
        default_state: Some(State::Todo),
        all_in_flight: false,
        spec: false,
        active_only: false,
    };
    let mut items = parse_markdown("ROADMAP.md", text, &role);
    for (n, i) in items.iter_mut().enumerate() {
        i.id = format!("i{n}");
    }
    items
}

/// The numbers of the rows that row `n` waits for.
fn waits(text: &str, n: usize) -> Vec<usize> {
    let items = read(text);
    let on = Named::new(&items).waits_for(&items[n]);
    on.iter().map(|o| o.id[1..].parse().unwrap()).collect()
}

#[test]
fn reads_every_item_a_row_names() {
    let list = |row: &str| {
        format!("- [ ] MP4 Guardrails card\n- [ ] AO6 Stay on\n- [ ] MP7 Survey\n- [ ] MP8 Draft\n- [ ] Decide whether to build AO15 and AO16\n- [ ] AR2 A command that starts the runner\n- [ ] AR3 Save the turns\n- [ ] {row}\n")
    };
    for (row, on) in [
        ("X, depends on MP4 Guardrails card, and after AO6", vec![0, 1]),
        ("X (depends on MP4 Guardrails card, and after AO6)", vec![0, 1]),
        ("X, depends on Decide whether to build AO15 and AO16, and after AO6", vec![4, 1]),
        ("X, depends on MP4 Guardrails card, and after MP7 and MP8", vec![0, 2, 3]),
        ("X, depends on AR2 A command that starts the runner, after AR3, and after owner work: the test repository, a rule", vec![5, 6]),
        ("X, depends on MP7 and MP8", vec![2, 3]),
        ("X, depends on MP4, AO6, MP7", vec![0, 1, 2]),
        ("X, depends on MP4 (PR #3), and after AO6", vec![0, 1]),
        ("X, depends on MP4. Also depends on AO6", vec![0, 1]),
        ("X, depends on MP4 and depends on AO6", vec![0, 1]),
        ("X, depends on MP4 and on MP4 Guardrails card, and after MP4", vec![0]),
        // the list ends with its sentence, and another remark is not a name
        ("X, depends on MP4. After AO6 there is more", vec![0]),
        ("X, depends on MP4, stay on budget", vec![0]),
        ("X, depends on nothing here", vec![]),
        ("X, dependent upon the weather, and after lunch", vec![]),
    ] {
        assert_eq!(waits(&list(row), 7), on, "{row}");
    }
}

#[test]
fn an_id_is_matched_whole_and_a_finished_item_holds_nothing() {
    // AR1 is done: AR10 and the row that mentions AR1 are not what is meant
    let text = "- [x] AR1 Save\n- [ ] AR10 Merge\n- [ ] Test AR1 again\n- [ ] X, depends on AR1\n- [ ] Y, depends on AR10, and after AR1\n";
    assert_eq!(waits(text, 3), Vec::<usize>::new());
    assert_eq!(waits(text, 4), [1]);
    // the same behind marks, at the end of a long row
    let long = "x ".repeat(130);
    let text = format!("- [x] AR1 Save\n- [ ] Test AR1 again\n- [ ] AR2 Run\n- [ ] X {long}, depends on **AR1**, and after `AR2`\n");
    assert_eq!(waits(&text, 3), [2]);
    // no row has the id, and only a longer one starts the same
    assert_eq!(
        waits("- [ ] AR10 Merge\n- [ ] X, depends on AR1\n", 1),
        Vec::<usize>::new()
    );
}

#[test]
fn rows_that_wait_for_the_same_item_do_not_wait_for_each_other() {
    let text = "- [ ] Bake bread, depends on flour ready, and after oven hot\n- [ ] Bake cake, depends on flour ready, and after oven hot\n- [ ] Get the flour ready\n- [ ] Make the oven hot\n";
    assert_eq!(waits(text, 0), [2, 3]);
    assert_eq!(waits(text, 1), [2, 3]);
    // a title can hold the words itself
    let text =
        "- [ ] Show what an item depends on\n- [ ] X, depends on Show what an item depends on\n";
    assert_eq!(waits(text, 1), [0]);
}

#[test]
fn reads_the_column_of_a_table() {
    let table = |head: &str, cell: &str| {
        format!("| ID | Task | {head} | Status |\n|---|---|---|---|\n| A1 | Workspace | none | done |\n| A2 | Window opens | A1 | todo |\n| A3 | Storage | — | todo |\n| B1 | Ingest | {cell} | todo |\n")
    };
    for (cell, on) in [
        ("A1", vec![]),
        ("A2, A3", vec![1, 2]),
        ("`A2`; A1", vec![1]),
        ("A2 and A3", vec![1, 2]),
        ("A2 (window)", vec![1]),
        ("Window opens", vec![1]),
        ("none", vec![]),
        ("storage", vec![]),
        ("—", vec![]),
    ] {
        for head in ["Depends on", "Dependencies", "Blocked by", "Waits for"] {
            assert_eq!(waits(&table(head, cell), 3), on, "{head}: {cell}");
        }
    }
    // any other column is not about this
    assert_eq!(waits(&table("Notes", "A2, A3"), 3), Vec::<usize>::new());
    // one cell too many: which one is it?
    assert_eq!(
        waits(&table("Depends on", "A2 | A3"), 3),
        Vec::<usize>::new()
    );
    let items = read(&table("Depends on", "A2, A3"));
    assert_eq!(items[3].depends.as_deref(), Some("A2, A3"));
    assert_eq!(items[3].text, "B1 — Ingest");
}

#[test]
fn a_name_in_the_middle_of_a_title_is_found_and_a_list_is_not_a_title() {
    let text = "- [ ] Bake, depends on AO6, Buy the flour\n- [ ] Cook, depends on the flour\n- [ ] Buy the flour\n- [ ] Finish the oven work\n- [ ] Ship, depends on the oven work and after Buy the flour\n- [ ] Show and tell, depends on show and hide\n- [ ] Show it\n";
    assert_eq!(waits(text, 1), [2]);
    assert_eq!(waits(text, 4), [3, 2]);
    assert_eq!(waits(text, 5), Vec::<usize>::new());
    let text = "- [ ] Rewrite ROADMAP.md now\n- [ ] AO6 Stay on\n- [ ] X, depends on Rewrite ROADMAP.md, and after AO6. After that, rest\n";
    assert_eq!(waits(text, 2), [0, 1]);
}

#[test]
fn a_title_is_found_behind_an_id_and_a_priority() {
    let text = "- [ ] A1 (P1) Bake bread\n- [ ] P2: Lay the table\n- [ ] P2P sync now\n- [ ] X, depends on nothing, Bake bread, Lay the table, sync now\n";
    assert_eq!(waits(text, 3), [0, 1]);
}

#[test]
fn a_table_in_another_file_with_the_same_ids_is_not_meant() {
    let mut items = read("- [ ] A1 Here\n- [ ] A2 Next, depends on A1\n");
    let mut other = items[0].clone();
    (other.id, other.file, other.text) = ("o".into(), "docs/OTHER.md".into(), "A1 There".into());
    items.insert(0, other);
    assert_eq!(Named::new(&items).waits_for(&items[2])[0].id, "i0");
}

#[test]
fn the_queue_puts_every_dependency_first_and_holds_with_any_of_them() {
    let p = |text: &str| Project {
        items: read(text),
        ..Default::default()
    };
    let q = build_queue(&p("- [ ] Eat, depends on Bake bread, and after Lay the table\n- [ ] Lay the table\n- [ ] Bake bread\n"));
    let ready: Vec<_> = q.ready.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ready, ["i1", "i2", "i0"]);
    assert_eq!(q.waits["i0"], ["i2", "i1"]);
    assert_eq!(q.waits.len(), 1);
    // the second one is blocked
    let q = build_queue(&p("- [ ] Eat, depends on Bake bread, and after Lay the table\n- [ ] Lay the table (blocked)\n- [ ] Bake bread\n"));
    let held = q.on_hold.iter().find(|h| h.id == "i0").unwrap();
    assert!(held.reason.contains("Lay the table"), "{}", held.reason);
    // items that wait for each other still come out, each once
    let q = build_queue(&p(
        "- [ ] Hen, depends on Egg here\n- [ ] Egg here, depends on Hen\n",
    ));
    assert_eq!(q.ready.len(), 2);
}

#[test]
fn a_name_for_a_new_row_means_that_item_only() {
    let text = "- [ ] MP4 Guardrails card, with a long text\n- [ ] Bake bread: rye\n- [ ] Bake bread: wheat\n- [ ] Buy flour and salt\n- [ ] Buy flour\n- [ ] Fix #12 at the door\n- [ ] Decide whether to build the new oven\n- [x] AR1 Done\n";
    let items = read(text);
    let named = Named::new(&items);
    let name = |n: usize| named.name_for(&items[n], &BTreeSet::new());
    assert_eq!(name(0).as_deref(), Some("MP4 Guardrails card"));
    assert_eq!((name(1), name(2)), (None, None));
    assert_eq!(name(3).as_deref(), Some("Buy flour and salt"));
    // it is also how another item starts
    assert_eq!(name(4), None);
    // would tie the new row to a pull request
    assert_eq!(name(5), None);
    // each name, put in a row, finds its item, alone and as the second one
    for (n, it) in items.iter().enumerate() {
        let Some(name) = named.name_for(it, &BTreeSet::new()) else {
            continue;
        };
        for row in [
            format!("New, depends on {name}"),
            format!("New, depends on Nothing at all, and after {name}"),
        ] {
            assert_eq!(
                waits(&format!("{text}- [ ] {row}\n"), items.len()),
                [n],
                "{row}"
            );
        }
    }
}

#[test]
fn names_items_of_other_projects() {
    let it = &read("- [ ] X, depends on shop: Open the door, and after bakery: Rye bread\n")[0];
    let of = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        in_other_projects(it),
        [of("shop", "open the door"), of("bakery", "rye bread")]
    );
}

#[test]
fn a_cell_finds_titles_as_written_and_ids_of_its_own_file() {
    let head = "| ID | Task | Depends on | Status |\n|---|---|---|---|\n";
    let text = format!("{head}| A2 | Door | A1 | todo |\n| A3 | Lamp | After launch checklist | todo |\n| A4 | Roof | after A3, B1 | todo |\n| A5 | Path | A3 and After launch checklist | todo |\n");
    let mut items = read(&text);
    let mut other = read("- [ ] A1 Another shed\n- [ ] B1 Bricks\n- [ ] After launch checklist\n");
    for (n, i) in other.iter_mut().enumerate() {
        i.id = format!("o{n}");
        i.file = "other.md".into();
    }
    items.extend(other);
    let named = Named::new(&items);
    let on = |n: usize| -> Vec<&str> {
        let on = named.waits_for(&items[n]).into_iter();
        on.map(|o| o.id.as_str()).collect()
    };
    // A1 is not in this file, which has other rows with an A; no row here has a B
    assert_eq!(on(0), Vec::<&str>::new());
    assert_eq!(on(1), ["o2"]);
    assert_eq!(on(2), ["i1", "o1"]);
    assert_eq!(on(3), ["i1", "o2"]);
}
