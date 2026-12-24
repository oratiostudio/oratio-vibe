//! An adapter that plays back a script, for tests of what sits above the adapters. It starts no process.

use super::*;

#[derive(Debug, Clone)]
pub struct FakeAdapter {
    pub events: Vec<AgentEvent>,
    pub report: Report,
}

impl Adapter for FakeAdapter {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            usage: true,
            live_usage: true,
            estimated_cost: true,
            dollar_limit: false,
            turn_limit: false,
            tool_allowlist: false,
            sandbox: false,
        }
    }

    fn containment(&self) -> Containment {
        Containment {
            sandbox: false,
            gaps: Vec::new(),
        }
    }

    fn run(
        &self,
        _job: &JobSpec,
        stop: &StopFlag,
        sink: &mut dyn FnMut(&AgentEvent),
    ) -> Result<Report, Error> {
        let mut report = self.report.clone();
        for event in &self.events {
            if stop.is_stopped() {
                report.outcome = Outcome::Stopped;
                break;
            }
            sink(event);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_the_script_and_stops_when_told() {
        let step = AgentEvent::Step {
            tool: "Read".into(),
            path: Some("a.rs".into()),
        };
        let fake = FakeAdapter {
            events: vec![step.clone(), step],
            report: Report {
                outcome: Outcome::Succeeded,
                session_id: Some("s".into()),
                usage: Tokens::default(),
                estimated_usd: None,
                duration: Duration::ZERO,
                turns: 1,
                steps: 2,
                unread_lines: 0,
            },
        };
        let job = JobSpec {
            worktree: PathBuf::new(),
            scratch: PathBuf::new(),
            item_id: String::new(),
            item_text: String::new(),
            tracker_file: String::new(),
            lead_prompt: String::new(),
            step: crate::state::TurnStep::Build,
            feedback: None,
            model: None,
            shell: true,
            allow_commands: Vec::new(),
            deny_read: Vec::new(),
            commit_name: String::new(),
            commit_email: String::new(),
            timeouts: Timeouts {
                wall: Duration::ZERO,
                idle: None,
                grace: Duration::ZERO,
            },
            max_usd: None,
            accept_not_contained: false,
        };
        let stop = StopFlag::default();
        let mut seen = 0;
        let r = fake.run(&job, &stop, &mut |_| seen += 1).unwrap();
        assert_eq!((seen, r.outcome), (2, Outcome::Succeeded));
        let r = fake.run(&job, &stop.clone(), &mut |_| stop.stop()).unwrap();
        assert_eq!(r.outcome, Outcome::Stopped);
    }
}
