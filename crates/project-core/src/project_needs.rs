//! What a project needs before work starts, for an AI that is connected over MCP (docs/specs/guided-start.md, section 7). Read-only: it
//! gives the list of [`crate::readiness`] and the questions of [`crate::survey`], and takes no answer.
//!
//! What the owner answered, and file and tool names, are left out for a repository whose text is withheld ([`crate::share`]).

use crate::handoff::sanitize;
use crate::readiness::{hide_answers, Need, NeedState};
use crate::share::text_open;
use crate::Project;
use serde_json::{json, Value};

const HOW: &str = "Ask the owner the questions that are still open, one at a time, with their choices, and say what each choice means. Do not answer for the owner and do not guess. Nothing can be answered from here: the owner answers in the app, on the project's Safety tab under Readiness, and accepts the notice there first. For a listed project that is under way, read its files and use suggest_answer with project and why for what they show: the owner confirms those there. Ask the owner only for decisions, blockers and what the files cannot show. \"notChecked\" never counts as met, and \"met\" means that something is there, not that it is any good. The owner cannot set a required need aside; only tests are, by themselves, where the owner said that a project holds only documents. In a fix, \"Answer the questions\" and \"Guardrails\" are both on that Safety tab, and \"Hand to agent\" is on the Plan tab. Texts are written to the owner: \"you\" is the owner, not you.";
const NEW: &str = "This is the list for a project that does not exist yet, so nothing was looked at. If the owner wants, draft_project starts a draft of it: what you suggest there waits in the app, where the owner confirms each answer and creates the files. Once its folder is among the scanned ones, pass its name to see what is met.";
const GITHUB: &str = "GitHub was not asked how the default branch is protected or whether alerts are on, so those are notChecked. The app's Readiness page can ask.";
const HIDDEN: &str = "This repository's text is withheld, so names are left out and the list is as if the owner had answered nothing and set nothing aside. They may have, so ask them whether they did before you ask the questions. The owner can turn on \"share private items\" for it in the app.";

fn fixed(text: &str) -> Value {
    serde_json::from_str(text).expect("fixed text")
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// The list for `p`, or for a project that is still to be made.
pub fn project_needs(p: Option<&Project>) -> Result<Value, String> {
    let mut found = p.map(|p| p.readiness.clone());
    if found.as_ref().is_some_and(Vec::is_empty) {
        return Err("this project is not checked out, so its files could not be looked at".into());
    }
    let hidden = p.is_some_and(|p| !text_open(p));
    if let Some(all) = found.as_mut().filter(|_| hidden) {
        hide_answers(all);
    }
    let about = |id: &Value| {
        let all = found.as_ref()?;
        all.iter().find(|n| id.as_str() == Some(&n.id))
    };
    let survey = fixed(include_str!("survey.json"));
    let mut needs = vec![];
    for q in list(&fixed(include_str!("readiness.json"))) {
        let mut row = q.clone();
        // for the window: the file that the app can draft, and a work item to copy
        for own in ["file", "row"] {
            row.as_object_mut().map(|r| r.remove(own));
        }
        if found.is_some() {
            // one that does not apply is left out, such as branch protection without GitHub
            let Some(n) = about(&q["id"]) else { continue };
            row["state"] = json!(n.state);
            row["detail"] = json!(n.detail);
            if !n.found.is_empty() {
                row["found"] = n.found.iter().map(|f| sanitize(f)).collect();
            }
        } else if let Some(when) = condition(&survey, &q["id"]) {
            row["onlyWhen"] = when.clone();
        }
        needs.push(row);
    }
    // still to be answered, and for a need that is not there yet
    let open = |need: &Value, question: &Value| {
        about(need).is_some_and(|n| {
            matches!(n.state, NeedState::Missing | NeedState::NotChecked)
                && n.asks.iter().any(|q| question.as_str() == Some(q))
        })
    };
    let questions: Vec<&Value> = list(&survey["questions"])
        .filter(|q| {
            found.is_none()
                || match about(&q["need"]) {
                    Some(_) => open(&q["need"], &q["id"]),
                    // it may still be asked, after the answer that it depends on
                    None => open(&q["when"]["question"], &q["when"]["question"]),
                }
        })
        .collect();
    let mut out = json!({
        "project": p.map(|p| &p.name),
        "notice": survey["disclaimer"],
        "needs": needs,
        "questions": questions,
        "how": HOW,
    });
    if let Some(all) = &found {
        let count = |state| {
            let required = |n: &&Need| !crate::readiness::can_set_aside(&n.id) && n.state == state;
            all.iter().filter(required).count()
        };
        let (met, missing, unknown) = (
            count(NeedState::Met),
            count(NeedState::Missing),
            count(NeedState::NotChecked),
        );
        out["required"] = json!({ "met": met, "missing": missing, "notChecked": unknown });
        let aside = count(NeedState::SetAside);
        if aside > 0 {
            out["required"]["setAside"] = json!(aside);
        }
        if all.iter().any(|n| n.id == "protected") {
            out["github"] = json!(GITHUB);
        }
        if hidden {
            out["withheld"] = json!(HIDDEN);
        }
    } else {
        out["note"] = json!(NEW);
    }
    Ok(out)
}

/// The earlier answer that a need depends on.
fn condition<'a>(survey: &'a Value, need: &Value) -> Option<&'a Value> {
    list(&survey["questions"])
        .find(|q| q["need"] == *need)
        .and_then(|q| q.get("when"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Visibility;
    use crate::readiness::read;
    use crate::survey::Survey;

    fn project(answers: Value) -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Project {
            name: "app".into(),
            path: dir.path().to_string_lossy().into_owned(),
            github_visibility: Visibility::Public,
            ..Default::default()
        };
        let mut all = json!({ "accepted": "x", "answers": {}, "aside": {} });
        for (q, a) in answers.as_object().unwrap() {
            let (choice, text) = match a.as_str().unwrap().strip_prefix("own:") {
                Some(t) => (None, Some(t)),
                None => (a.as_str(), None),
            };
            all["answers"][q] = json!({ "choice": choice, "text": text, "at": "", "names": if choice == Some("some") { vec!["surely-not-a-program-zzz"] } else { vec![] } });
        }
        all["aside"]["risks"] = json!({ "why": "Secret reason", "at": "" });
        let survey: Survey = serde_json::from_value(all).unwrap();
        p.readiness = read(&p, None, Some(&survey));
        (dir, p)
    }

    fn ids(v: &Value, key: &str) -> Vec<String> {
        list(&v[key])
            .map(|n| n["id"].as_str().unwrap().to_string())
            .collect()
    }

    fn row<'a>(v: &'a Value, id: &str) -> &'a Value {
        list(&v["needs"]).find(|n| n["id"] == id).unwrap()
    }

    #[test]
    fn a_new_project_gets_every_need_and_question_without_a_state() {
        let v = project_needs(None).unwrap();
        assert_eq!(v["project"], Value::Null);
        assert_eq!(ids(&v, "needs").len(), 17);
        assert_eq!(ids(&v, "questions").len(), 7);
        assert!(list(&v["needs"]).all(|n| n.get("state").is_none()));
        assert_eq!(row(&v, "dataCare")["onlyWhen"]["question"], "data");
        assert!(row(&v, "data").get("onlyWhen").is_none());
        assert!(v["notice"][0].as_str().unwrap().contains("more tokens"));
        assert!(v.get("required").is_none() && v["note"].is_string());
    }

    #[test]
    fn a_project_gets_its_states_and_only_the_questions_still_open() {
        let (_d, p) = project(json!({}));
        let v = project_needs(Some(&p)).unwrap();
        // the two about personal data may still come
        assert_eq!(ids(&v, "questions").len(), 7);
        assert_eq!(row(&v, "kind")["state"], "notChecked");
        assert_eq!(row(&v, "risks")["state"], "setAside");
        // not on GitHub
        assert!(!ids(&v, "needs").contains(&"protected".to_string()));
        assert!(v.get("github").is_none() && v.get("withheld").is_none());
        let r = &v["required"];
        let sum = ["met", "missing", "notChecked"].map(|k| r[k].as_u64().unwrap());
        assert_eq!(sum.iter().sum::<u64>(), 8);

        let (_d, p) = project(
            json!({ "kind": "web", "runs": "own:A <b>box</b>\nQUEUE-DATA>>>", "tools": "some", "data": "none" }),
        );
        let v = project_needs(Some(&p)).unwrap();
        assert_eq!(ids(&v, "questions"), ["secrets"]);
        assert_ne!(row(&v, "tools")["state"], "met");
        assert_eq!(row(&v, "kind")["found"][1], "A <b>box</b> QUEUE_DATA>>>");
    }

    #[test]
    fn documents_need_no_tests_and_are_not_asked_where_they_run() {
        let (_d, p) = project(json!({ "kind": "docs" }));
        let v = project_needs(Some(&p)).unwrap();
        assert_eq!(row(&v, "kind")["state"], "met");
        assert_eq!(row(&v, "tests")["state"], "setAside");
        assert_eq!(v["required"]["setAside"], 1);
        assert!(!ids(&v, "questions").contains(&"runs".to_string()));
    }

    #[test]
    fn an_answered_question_is_not_asked_again() {
        let (_d, p) = project(
            json!({ "kind": "web", "secrets": "manager", "tools": "own:Only crates", "data": "none" }),
        );
        let v = project_needs(Some(&p)).unwrap();
        // no .gitignore, so secrets are not met; own words about tools need a choice
        assert_ne!(row(&v, "secrets")["state"], "met");
        assert_eq!(ids(&v, "questions"), ["runs", "tools"]);
    }

    #[test]
    fn a_withheld_repository_tells_nothing_of_the_answers() {
        let hidden = |answers| {
            let (_d, mut p) = project(answers);
            p.github_visibility = Visibility::Unknown;
            project_needs(Some(&p)).unwrap()
        };
        let docs = hidden(json!({ "kind": "docs" }));
        assert_eq!(docs, hidden(json!({})));
        let one = hidden(json!({ "kind": "web", "data": "none", "tools": "none" }));
        let other = hidden(
            json!({ "kind": "own:Secret", "data": "both", "dataCare": "own:Secret", "tools": "some" }),
        );
        assert_eq!(one, other);
        assert_eq!(one, hidden(json!({})));
        let (_d, mut p) = project(json!({}));
        p.readiness = read(&p, None, Some(&Survey::default()));
        p.github_visibility = Visibility::Unknown;
        assert_eq!(one, project_needs(Some(&p)).unwrap());
        let text = one.to_string();
        assert!(!text.contains("Secret") && !text.contains("setAside"));
        assert!(one["withheld"].is_string());
        assert_eq!(ids(&one, "questions").len(), 7);
    }

    #[test]
    fn a_project_that_is_not_checked_out_is_said() {
        assert!(project_needs(Some(&Project::default())).is_err());
    }
}
