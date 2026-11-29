//! One-shot frontend for the application command/event protocol.

use std::{
    io::{self, Write},
    process::ExitCode,
};

use serde::Serialize;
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
    StreamJson,
}

/// Public JSONL payloads, independent of the internal application protocol.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum StreamEvent<'a> {
    Started,
    ModelResponse {
        content: &'a str,
        input_tokens: Option<u64>,
        cache_hit_tokens: Option<u64>,
        context_tokens: Option<u64>,
    },
    ToolCall {
        id: &'a str,
        name: &'a str,
        arguments: &'a str,
    },
    ToolDelta {
        id: &'a str,
        content: &'a str,
    },
    ToolResult {
        id: &'a str,
        name: &'a str,
        output: &'a str,
        success: bool,
    },
    Notice {
        message: &'a str,
    },
    Result {
        #[serde(flatten)]
        result: &'a RunResult,
    },
}

impl<'a> From<&'a AppEvent> for Option<StreamEvent<'a>> {
    fn from(event: &'a AppEvent) -> Self {
        match event {
            AppEvent::Started => Some(StreamEvent::Started),
            AppEvent::ModelResponse {
                content,
                input_tokens,
                cache_hit_tokens,
                context_tokens,
            } => Some(StreamEvent::ModelResponse {
                content,
                input_tokens: *input_tokens,
                cache_hit_tokens: *cache_hit_tokens,
                context_tokens: *context_tokens,
            }),
            AppEvent::ToolCall {
                id,
                name,
                arguments,
            } => Some(StreamEvent::ToolCall {
                id,
                name,
                arguments,
            }),
            AppEvent::ToolDelta(delta) => Some(StreamEvent::ToolDelta {
                id: &delta.id,
                content: &delta.content,
            }),
            AppEvent::ToolResult {
                id,
                name,
                output,
                success,
            } => Some(StreamEvent::ToolResult {
                id,
                name,
                output,
                success: *success,
            }),
            AppEvent::Notice(message) => Some(StreamEvent::Notice { message }),
            // Final results are printed separately after backend shutdown.
            AppEvent::RunFinished(_) => None,
            _ => None,
        }
    }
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
        let mut output = io::stdout();
        tokio::select! {
            result = self.consume_events(&mut events, &mut output, &mut diagnostics) => result,
            signal = tokio::signal::ctrl_c() => {
                signal?;
                commands.send(AppCommand::Cancel).await
                    .map_err(|error| AppError::Channel(Box::new(error)))?;
                self.consume_events(&mut events, &mut output, &mut diagnostics).await
            }
        }
    }

    async fn consume_events(
        &self,
        events: &mut mpsc::Receiver<AppEvent>,
        output: &mut impl Write,
        diagnostics: &mut impl Write,
    ) -> Result<RunResult, AppError> {
        while let Some(event) = events.recv().await {
            if matches!(self.format, OutputFormat::StreamJson) {
                let payload = Option::<StreamEvent<'_>>::from(&event);
                self.write_stream_event(payload.as_ref(), output)?;
            }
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

    fn write_stream_event(
        &self,
        event: Option<&StreamEvent<'_>>,
        output: &mut impl Write,
    ) -> Result<(), AppError> {
        if let Some(event) = event {
            serde_json::to_writer(&mut *output, event)?;
            writeln!(output)?;
            output.flush()?;
        }

        Ok(())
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
            OutputFormat::StreamJson => {
                self.write_stream_event(Some(&StreamEvent::Result { result }), output)?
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

    #[derive(Default)]
    struct FlushedOutput {
        bytes: Vec<u8>,
        flushes: usize,
    }

    impl Write for FlushedOutput {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    #[tokio::test]
    async fn streams_ordered_events_and_flushes_before_the_final_result() {
        let (tx, mut rx) = mpsc::channel(10);
        for event in [
            AppEvent::Started,
            AppEvent::ModelResponse {
                content: "Checking\nfiles".into(),
                input_tokens: Some(10),
                cache_hit_tokens: Some(0),
                context_tokens: Some(12),
            },
            AppEvent::ToolCall {
                id: "call".into(),
                name: "read".into(),
                arguments: "{}".into(),
            },
            AppEvent::ToolDelta(tool::ToolDelta {
                id: "call".into(),
                content: "progress\n".into(),
            }),
            AppEvent::ToolResult {
                id: "call".into(),
                name: "read".into(),
                output: "file contents\n".into(),
                success: true,
            },
            AppEvent::Notice("Notice".into()),
        ] {
            tx.send(event).await.unwrap();
        }
        let expected = RunResult::failed("provider unavailable");
        tx.send(AppEvent::RunFinished(expected.clone()))
            .await
            .unwrap();
        let headless = Headless::new(OutputFormat::StreamJson);
        let mut output = FlushedOutput::default();
        let mut diagnostics = Vec::new();
        let result = headless
            .consume_events(&mut rx, &mut output, &mut diagnostics)
            .await
            .unwrap();
        assert_eq!(result, expected);
        assert_eq!(output.flushes, 6);
        let values: Vec<serde_json::Value> = String::from_utf8(output.bytes.clone())
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let types: Vec<_> = values
            .iter()
            .map(|value| value["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            types,
            [
                "started",
                "model_response",
                "tool_call",
                "tool_delta",
                "tool_result",
                "notice"
            ]
        );
        assert_eq!(values[1]["content"], "Checking\nfiles");
        assert_eq!(values[3]["content"], "progress\n");
        assert_eq!(values[4]["success"], true);
        assert_eq!(diagnostics, b"Notice\n");
        headless
            .write_result(&result, &mut output, &mut diagnostics)
            .unwrap();
        let text = String::from_utf8(output.bytes).unwrap();
        assert_eq!(text.lines().count(), 7);
        let last: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        assert_eq!(last["type"], "result");
        assert_eq!(last["outcome"], "failed");
        assert_eq!(last["error"], "provider unavailable");
    }

    #[test]
    fn stream_results_cover_all_outcomes_including_startup_failures() {
        for outcome in [
            TurnOutcome::Completed,
            TurnOutcome::Failed,
            TurnOutcome::Cancelled,
        ] {
            let mut result = RunResult::failed("failure before startup");
            result.outcome = outcome;
            let mut output = Vec::new();
            Headless::new(OutputFormat::StreamJson)
                .write_result(&result, &mut output, &mut Vec::new())
                .unwrap();
            let text = String::from_utf8(output).unwrap();
            assert_eq!(text.lines().count(), 1);
            let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(
                value.as_object_mut().unwrap().remove("type").unwrap(),
                "result"
            );
            assert_eq!(value, serde_json::to_value(result).unwrap());
        }
    }

    #[test]
    fn stream_output_errors_propagate() {
        assert!(
            Headless::new(OutputFormat::StreamJson)
                .write_stream_event(
                    Some(&StreamEvent::Started),
                    &mut io::Cursor::new(&mut [0_u8; 0][..])
                )
                .is_err()
        );
    }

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
            .consume_events(&mut rx, &mut Vec::new(), &mut diagnostics)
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
            .consume_events(&mut rx, &mut Vec::new(), &mut Vec::new())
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
                .consume_events(&mut rx, &mut Vec::new(), &mut Vec::new())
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
        assert_eq!(
            serde_json::Deserializer::from_slice(&output)
                .into_iter::<serde_json::Value>()
                .count(),
            1
        );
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
