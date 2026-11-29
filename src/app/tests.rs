use super::*;
use crate::session::Event;
use ai_sdk::Message;

fn start(directory: &std::path::Path) -> Session {
    let mut session = Session::create(directory).unwrap();
    session
        .record(Event::SessionStarted {
            system_prompt: "system".into(),
            directory: directory.into(),
        })
        .unwrap();
    session
        .record(Event::PromptSubmitted {
            content: "hello".into(),
        })
        .unwrap();
    session
}

fn respond(session: &mut Session, content: &str, usage: SessionUsage) {
    let request_sequence = session.record(Event::ModelRequested).unwrap();
    session
        .record(Event::ModelResponded {
            request_sequence,
            message: Box::new(Message::Assistant {
                content: content.into(),
                tool_calls: Vec::new(),
                provider_details: None,
            }),
            context_tokens: None,
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_hit_tokens: usage.cache_hit_tokens,
        })
        .unwrap();
}

fn usage(input: u64, output: u64) -> SessionUsage {
    SessionUsage {
        input_tokens: Some(input),
        output_tokens: Some(output),
        cache_hit_tokens: Some(0),
        incomplete: false,
    }
}

#[test]
fn result_uses_final_response_and_sums_all_prompts() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = start(directory.path());
    respond(&mut session, "Previous turn", usage(500, 100));
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Completed,
            error: None,
        })
        .unwrap();
    session
        .record(Event::PromptSubmitted {
            content: "next".into(),
        })
        .unwrap();
    respond(&mut session, "Working on it", usage(10, 2));
    respond(&mut session, "Final answer", usage(20, 3));
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Completed,
            error: None,
        })
        .unwrap();

    let result = RunResult::from(&session);
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.response, "Final answer");
    assert_eq!(result.usage, usage(530, 105));
    assert!(result.error.is_none());
    let id = result.session_id.unwrap();
    assert!(id.starts_with("session-"));
    assert!(id.ends_with(".jsonl"));
    let data = crate::session::SessionData::load(directory.path().join(id)).unwrap();
    assert_eq!(data, session.data);
}

#[test]
fn usage_survives_clearing_the_conversation() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = start(directory.path());
    respond(&mut session, "Earlier answer", usage(100, 10));
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Completed,
            error: None,
        })
        .unwrap();
    session.record(Event::ConversationCleared).unwrap();
    session
        .record(Event::PromptSubmitted {
            content: "new prompt".into(),
        })
        .unwrap();
    respond(&mut session, "New answer", usage(20, 3));
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Completed,
            error: None,
        })
        .unwrap();

    let result = RunResult::from(&session);
    assert_eq!(result.response, "New answer");
    assert_eq!(result.usage, usage(120, 13));
    assert_eq!(result.outcome, TurnOutcome::Completed);
}

#[test]
fn new_prompt_does_not_reuse_the_previous_response_or_outcome() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = start(directory.path());
    respond(&mut session, "Earlier answer", usage(100, 10));
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Completed,
            error: None,
        })
        .unwrap();
    session
        .record(Event::PromptSubmitted {
            content: "new prompt".into(),
        })
        .unwrap();
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Failed,
            error: Some("request failed".into()),
        })
        .unwrap();

    let result = RunResult::from(&session);
    assert!(result.response.is_empty());
    assert_eq!(result.outcome, TurnOutcome::Failed);
    assert_eq!(result.error.as_deref(), Some("request failed"));
    assert_eq!(result.usage, usage(100, 10));
}

#[test]
fn failed_and_cancelled_turns_retain_partial_response_and_usage() {
    for outcome in [TurnOutcome::Failed, TurnOutcome::Cancelled] {
        let directory = tempfile::tempdir().unwrap();
        let mut session = start(directory.path());
        respond(&mut session, "Partial answer", usage(10, 2));
        session
            .record(Event::TurnFinished {
                outcome,
                error: Some("stopped".into()),
            })
            .unwrap();
        let result = RunResult::from(&session);
        assert_eq!(result.outcome, outcome);
        assert_eq!(result.response, "Partial answer");
        assert_eq!(result.usage, usage(10, 2));
        assert_eq!(result.error.as_deref(), Some("stopped"));
    }
}

#[test]
fn missing_usage_does_not_erase_reported_totals() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = start(directory.path());
    respond(&mut session, "first", SessionUsage::default());
    respond(&mut session, "second", usage(20, 3));
    respond(&mut session, "third", SessionUsage::default());
    respond(&mut session, "fourth", usage(10, 2));
    assert_eq!(
        RunResult::from(&session).usage,
        SessionUsage {
            incomplete: true,
            ..usage(30, 5)
        }
    );
}

#[test]
fn sums_reported_fields_independently() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = start(directory.path());
    respond(
        &mut session,
        "first",
        SessionUsage {
            input_tokens: Some(10),
            output_tokens: None,
            cache_hit_tokens: None,
            ..Default::default()
        },
    );
    respond(
        &mut session,
        "second",
        SessionUsage {
            input_tokens: None,
            output_tokens: Some(3),
            cache_hit_tokens: None,
            ..Default::default()
        },
    );
    assert_eq!(
        RunResult::from(&session).usage,
        SessionUsage {
            input_tokens: Some(10),
            output_tokens: Some(3),
            cache_hit_tokens: None,
            incomplete: true,
        }
    );
}

#[test]
fn no_responses_have_no_missing_reports() {
    let directory = tempfile::tempdir().unwrap();
    let session = start(directory.path());
    assert_eq!(RunResult::from(&session).usage, SessionUsage::default());
}

#[test]
fn entirely_unreported_usage_is_incomplete() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = start(directory.path());
    respond(&mut session, "answer", SessionUsage::default());
    assert_eq!(
        RunResult::from(&session).usage,
        SessionUsage {
            incomplete: true,
            ..Default::default()
        }
    );
}

#[test]
fn reopening_rebuilds_result_state_and_continues_usage() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = start(directory.path());
    respond(&mut session, "first answer", usage(100, 10));
    respond(&mut session, "partial answer", SessionUsage::default());
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Failed,
            error: Some("request failed".into()),
        })
        .unwrap();
    let expected = RunResult::from(&session);
    let path = directory.path().join(expected.session_id.as_ref().unwrap());
    drop(session);

    let mut session = Session::open(path).unwrap();
    assert_eq!(RunResult::from(&session), expected);
    session.record(Event::ConversationCleared).unwrap();
    assert!(session.data.state.response.is_empty());
    assert!(session.data.state.outcome.is_none());
    assert!(session.data.state.error.is_none());
    assert_eq!(session.data.state.usage, expected.usage);

    session
        .record(Event::PromptSubmitted {
            content: "try again".into(),
        })
        .unwrap();
    respond(&mut session, "final answer", usage(20, 3));
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Completed,
            error: None,
        })
        .unwrap();
    let result = RunResult::from(&session);
    assert_eq!(result.response, "final answer");
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert!(result.error.is_none());
    assert_eq!(
        result.usage,
        SessionUsage {
            incomplete: true,
            ..usage(120, 13)
        }
    );
}

#[test]
fn submitting_a_prompt_resets_only_the_latest_turn_state() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = start(directory.path());
    respond(&mut session, "old answer", usage(100, 10));
    session
        .record(Event::TurnFinished {
            outcome: TurnOutcome::Failed,
            error: Some("old error".into()),
        })
        .unwrap();
    session
        .record(Event::PromptSubmitted {
            content: "new prompt".into(),
        })
        .unwrap();

    let state = &session.data.state;
    assert!(state.response.is_empty());
    assert!(state.error.is_none());
    assert!(state.outcome.is_none());
    assert_eq!(state.usage, usage(100, 10));
    let result = RunResult::from(&session);
    assert!(result.response.is_empty());
    assert_eq!(result.error.as_deref(), Some("turn did not finish"));
}

#[test]
fn old_model_response_records_without_output_usage_still_load() {
    let event = Event::ModelResponded {
        request_sequence: 1,
        message: Box::new(Message::Assistant {
            content: "old response".into(),
            tool_calls: Vec::new(),
            provider_details: None,
        }),
        context_tokens: None,
        input_tokens: Some(5),
        output_tokens: Some(3),
        cache_hit_tokens: None,
    };
    let mut json = serde_json::to_value(event).unwrap();
    json.as_object_mut().unwrap().remove("output_tokens");
    let decoded: Event = serde_json::from_value(json).unwrap();
    assert!(matches!(
        decoded,
        Event::ModelResponded {
            output_tokens: None,
            ..
        }
    ));
}
