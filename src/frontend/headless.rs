//! One-shot frontend for the application command/event protocol.

use std::{
    io::{self, Write},
    process::ExitCode,
};

use tokio::sync::mpsc;

use crate::{
    app::RunResult,
    comms::{AppCommand, AppEvent},
    error::AppError,
    session::TurnOutcome,
};

#[derive(Clone, Copy, Debug)]
pub enum OutputFormat {
    Text,
    Json,
}

pub struct Headless {
    format: OutputFormat,
}

impl Headless {
    pub fn new(format: OutputFormat) -> Self {
        Self { format }
    }

    pub async fn run(
        &self,
        prompt: String,
        commands: mpsc::Sender<AppCommand>,
        mut events: mpsc::Receiver<AppEvent>,
    ) -> Result<RunResult, AppError> {
        commands
            .send(AppCommand::SubmitPrompt(prompt))
            .await
            .map_err(|error| AppError::Channel(Box::new(error)))?;

        let mut diagnostics = io::stderr();
        tokio::select! {
            result = self.consume_events(&mut events, &mut diagnostics) => result,
            signal = tokio::signal::ctrl_c() => {
                signal?;
                commands.send(AppCommand::Cancel).await
                    .map_err(|error| AppError::Channel(Box::new(error)))?;
                self.consume_events(&mut events, &mut diagnostics).await
            }
        }
    }

    async fn consume_events(
        &self,
        events: &mut mpsc::Receiver<AppEvent>,
        diagnostics: &mut impl Write,
    ) -> Result<RunResult, AppError> {
        while let Some(event) = events.recv().await {
            match event {
                AppEvent::Notice(message) => writeln!(diagnostics, "{message}")?,
                AppEvent::RunFinished(result) => return Ok(result),
                _ => {}
            }
        }
        Err(AppError::Channel(
            "application event channel closed before the turn completed".into(),
        ))
    }

    pub fn print_result(&self, result: RunResult) -> ExitCode {
        if let Err(error) = self.write_result(&result, &mut io::stdout(), &mut io::stderr()) {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
        if result.outcome == TurnOutcome::Completed {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    fn write_result(
        &self,
        result: &RunResult,
        output: &mut impl Write,
        diagnostics: &mut impl Write,
    ) -> Result<(), AppError> {
        match self.format {
            OutputFormat::Text if !result.response.is_empty() => {
                writeln!(output, "{}", result.response)?
            }
            OutputFormat::Text => {}
            OutputFormat::Json => {
                serde_json::to_writer_pretty(&mut *output, result)?;
                writeln!(output)?;
            }
        }
        output.flush()?;
        if let Some(error) = &result.error {
            writeln!(diagnostics, "{error}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn run_submits_the_prompt_and_returns_the_final_result() {
        let (commands, mut commands_rx) = mpsc::channel(1);
        let (events_tx, events) = mpsc::channel(1);
        let expected = RunResult::failed("provider unavailable");
        let backend_result = expected.clone();
        let backend = tokio::spawn(async move {
            assert!(matches!(commands_rx.recv().await,
                Some(AppCommand::SubmitPrompt(prompt)) if prompt == "hello"));
            events_tx
                .send(AppEvent::RunFinished(backend_result))
                .await
                .unwrap();
        });
        let headless = Headless::new(OutputFormat::Json);
        assert_eq!(
            headless
                .run("hello".into(), commands, events)
                .await
                .unwrap(),
            expected
        );
        backend.await.unwrap();
    }

    #[tokio::test]
    async fn collects_final_result_and_routes_notices_to_stderr() {
        let (tx, mut rx) = mpsc::channel(10);
        tx.send(AppEvent::Started).await.unwrap();
        tx.send(AppEvent::ToolResult {
            id: "call".into(),
            name: "read".into(),
            output: "tool output".into(),
            success: true,
        })
        .await
        .unwrap();
        tx.send(AppEvent::ModelResponse {
            content: "Answer".into(),
            input_tokens: None,
            cache_hit_tokens: None,
            context_tokens: None,
        })
        .await
        .unwrap();
        tx.send(AppEvent::Notice("Notice".into())).await.unwrap();
        let expected = RunResult {
            outcome: crate::session::TurnOutcome::Completed,
            session_id: Some("session-example.jsonl".into()),
            response: "Final answer".into(),
            usage: Default::default(),
            error: None,
        };
        tx.send(AppEvent::RunFinished(expected.clone()))
            .await
            .unwrap();
        let mut diagnostics = Vec::new();
        let headless = Headless::new(OutputFormat::Text);
        let result = headless
            .consume_events(&mut rx, &mut diagnostics)
            .await
            .unwrap();
        assert_eq!(result, expected);
        assert_eq!(diagnostics, b"Notice\n");
    }

    #[tokio::test]
    async fn failed_turn_returns_a_structured_result() {
        let (tx, mut rx) = mpsc::channel(1);
        tx.send(AppEvent::RunFinished(RunResult::failed(
            "provider unavailable",
        )))
        .await
        .unwrap();
        let headless = Headless::new(OutputFormat::Text);
        let result = headless
            .consume_events(&mut rx, &mut Vec::new())
            .await
            .unwrap();
        assert_eq!(result.error.as_deref(), Some("provider unavailable"));
    }

    #[tokio::test]
    async fn closed_channel_is_not_success() {
        let (tx, mut rx) = mpsc::channel(1);
        drop(tx);
        let headless = Headless::new(OutputFormat::Text);
        assert!(
            headless
                .consume_events(&mut rx, &mut Vec::new())
                .await
                .is_err()
        );
    }

    #[test]
    fn formats_one_json_result_including_failures() {
        let result = RunResult::failed("provider unavailable");
        let mut output = Vec::new();
        let mut diagnostics = Vec::new();
        Headless::new(OutputFormat::Json)
            .write_result(&result, &mut output, &mut diagnostics)
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "outcome": "failed", "session_id": null, "response": "",
                "usage": { "input_tokens": null, "output_tokens": null, "cache_hit_tokens": null, "incomplete": false },
                "error": "provider unavailable"
            })
        );
        assert_eq!(String::from_utf8(output).unwrap().lines().count(), 1);
        assert_eq!(diagnostics, b"provider unavailable\n");
    }

    #[test]
    fn text_prints_only_the_final_response() {
        let mut result = RunResult::failed("interrupted");
        result.response = "Partial response".into();
        let mut output = Vec::new();
        let mut diagnostics = Vec::new();
        Headless::new(OutputFormat::Text)
            .write_result(&result, &mut output, &mut diagnostics)
            .unwrap();
        assert_eq!(output, b"Partial response\n");
        assert_eq!(diagnostics, b"interrupted\n");
    }
}
