use crate::{
    agent::Agent,
    app::{App, RunResult},
    comms::{AppCommand, AppEvent},
    config::{AppConfig, ModelConfig, provider::ProviderId},
    error::AppError,
    frontend::{
        headless::{self, Headless},
        tui::Tui,
    },
    session::TurnOutcome,
    tool_registry::get_tools,
};
use clap::{Parser, ValueEnum};
use std::process::ExitCode;
use tokio::{
    sync::mpsc,
    task::{JoinHandle, spawn_blocking},
};

mod agent;
mod app;
mod comms;
mod config;
mod error;
mod frontend;
mod model_catalog;
mod provider_manager;
mod session;
mod telemetry;
mod tool_registry;
mod utils;

#[derive(Debug, Parser)]
#[command(version, about = "A coding agent with interactive and headless modes")]
struct Cli {
    /// Initial prompt for the interactive session, or the prompt to print.
    prompt: Option<String>,

    /// Print the response and exit without opening the terminal UI.
    #[arg(short = 'p', long, requires = "prompt")]
    print: bool,

    /// Output representation for --print (text, json, or stream-json).
    #[arg(long, value_enum, default_value = "text", requires = "print")]
    output_format: OutputFormat,

    /// Provider to use instead of the configured provider.
    #[arg(long)]
    provider: Option<ProviderId>,

    /// Model ID to use instead of the configured model.
    #[arg(short = 'm', long)]
    model: Option<String>,
}

impl Cli {
    fn apply_overrides(&self, config: &mut AppConfig) -> Result<(), AppError> {
        if self.provider.is_none() && self.model.is_none() {
            return Ok(());
        }

        let provider = self
            .provider
            .or_else(|| config.model.as_ref().map(|selection| selection.provider))
            .ok_or_else(|| {
                AppError::Input("--model requires --provider when no provider is configured".into())
            })?;

        let model = self
            .model
            .clone()
            .or_else(|| {
                config
                    .model
                    .as_ref()
                    .map(|selection| selection.model.clone())
            })
            .ok_or_else(|| {
                AppError::Input("--provider requires --model when no model is configured".into())
            })?;

        if model.trim().is_empty() {
            return Err(AppError::Input("model must not be empty".into()));
        }

        config.model = Some(ModelConfig { provider, model });
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
    StreamJson,
}

impl From<OutputFormat> for headless::OutputFormat {
    fn from(format: OutputFormat) -> Self {
        match format {
            OutputFormat::Text => Self::Text,
            OutputFormat::Json => Self::Json,
            OutputFormat::StreamJson => Self::StreamJson,
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let print = cli.print;
    let headless = Headless::new(cli.output_format.into());

    let result = async {
        if let Some(prompt) = &cli.prompt
            && prompt.trim().is_empty()
        {
            return Err(AppError::Input("prompt must not be empty".into()));
        }

        let mut config = AppConfig::load().map_err(AppError::Config)?;
        cli.apply_overrides(&mut config)?;
        let telemetry_config = config.opentelemetry;

        let _telemetry = match spawn_blocking(move || telemetry::init(telemetry_config))
            .await
            .map_err(AppError::Task)?
        {
            Ok(telemetry) => telemetry,
            Err(error) => {
                eprintln!("Telemetry disabled: {error}");
                None
            }
        };

        let (commands_tx, commands_rx) = mpsc::channel::<AppCommand>(100);
        let (events_tx, events_rx) = mpsc::channel::<AppEvent>(100);

        let mut app = App::new(
            Agent::new(get_tools())?,
            include_str!("../public/prompts/system_prompt.md").into(),
            config.model,
            config.provider,
            events_tx,
            commands_rx,
        )
        .await?;

        let app_task = tokio::spawn(async move { app.run().await });

        if print {
            run_cli(
                cli.prompt.expect("clap requires a prompt with --print"),
                &headless,
                commands_tx,
                events_rx,
                app_task,
            )
            .await
        } else {
            run_tui(cli.prompt, commands_tx, events_rx, app_task).await
        }
    }
    .await;

    match result {
        Ok(code) => code,
        Err(error) if print => headless.print_result(RunResult::failed(error.to_string())),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run_tui(
    prompt: Option<String>,
    commands: mpsc::Sender<AppCommand>,
    events: mpsc::Receiver<AppEvent>,
    app_task: JoinHandle<Result<(), AppError>>,
) -> Result<ExitCode, AppError> {
    let frontend_result = {
        // Drop the frontend's event receiver before shutting down the backend.
        let mut tui = Tui::new(commands.clone(), events);
        if let Some(prompt) = prompt {
            tui.submit_prompt(prompt);
        }
        tui.run().await.map_err(AppError::Terminal)
    };
    let app_result = shutdown(commands, app_task).await;
    frontend_result?;
    app_result?;
    Ok(ExitCode::SUCCESS)
}

async fn run_cli(
    prompt: String,
    headless: &Headless,
    commands: mpsc::Sender<AppCommand>,
    events: mpsc::Receiver<AppEvent>,
    app_task: JoinHandle<Result<(), AppError>>,
) -> Result<ExitCode, AppError> {
    let frontend_result = headless.run(prompt, commands.clone(), events).await;
    let app_result = shutdown(commands, app_task).await;
    let result = frontend_result?;
    // A structured backend failure already carries its error and session.
    if result.outcome == TurnOutcome::Completed {
        app_result?;
    }
    Ok(headless.print_result(result))
}

async fn shutdown(
    commands: mpsc::Sender<AppCommand>,
    app_task: JoinHandle<Result<(), AppError>>,
) -> Result<(), AppError> {
    let _ = commands.send(AppCommand::Shutdown).await;
    match app_task.await.map_err(AppError::Task)? {
        Err(AppError::Channel(error)) if error.is::<mpsc::error::SendError<AppEvent>>() => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configured() -> AppConfig {
        AppConfig {
            model: Some(ModelConfig {
                provider: ProviderId::OpenAI,
                model: "old-model".into(),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn omitted_overrides_preserve_configuration() {
        let cli = Cli::try_parse_from(["sdk"]).unwrap();
        let mut config = configured();
        cli.apply_overrides(&mut config).unwrap();
        let model = config.model.unwrap();
        assert_eq!(model.provider, ProviderId::OpenAI);
        assert_eq!(model.model, "old-model");
        let mut config = AppConfig::default();
        cli.apply_overrides(&mut config).unwrap();
        assert!(config.model.is_none());
    }

    #[test]
    fn both_overrides_work_without_a_configured_selection() {
        let cli = Cli::try_parse_from(["sdk", "--provider", "anthropic", "--model", "new-model"])
            .unwrap();
        let mut config = AppConfig::default();
        cli.apply_overrides(&mut config).unwrap();
        let model = config.model.unwrap();
        assert_eq!(model.provider, ProviderId::Anthropic);
        assert_eq!(model.model, "new-model");
    }

    #[test]
    fn individual_overrides_retain_the_other_configured_value() {
        let cli = Cli::try_parse_from(["sdk", "--model", "new-model"]).unwrap();
        let mut config = configured();
        cli.apply_overrides(&mut config).unwrap();
        let model = config.model.unwrap();
        assert_eq!(model.provider, ProviderId::OpenAI);
        assert_eq!(model.model, "new-model");
        let cli = Cli::try_parse_from(["sdk", "--provider", "openrouter"]).unwrap();
        let mut config = configured();
        cli.apply_overrides(&mut config).unwrap();
        let model = config.model.unwrap();
        assert_eq!(model.provider, ProviderId::OpenRouter);
        assert_eq!(model.model, "old-model");
    }

    #[test]
    fn incomplete_or_empty_overrides_fail_without_changing_selection() {
        let mut config = AppConfig::default();
        for args in [
            vec!["sdk", "--model", "model"],
            vec!["sdk", "--provider", "openai"],
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(
                cli.apply_overrides(&mut config),
                Err(AppError::Input(_))
            ));
            assert!(config.model.is_none());
        }
        let cli = Cli::try_parse_from(["sdk", "--model", " \n"]).unwrap();
        let mut config = configured();
        assert!(matches!(
            cli.apply_overrides(&mut config),
            Err(AppError::Input(_))
        ));
        assert_eq!(config.model.unwrap().model, "old-model");
    }

    #[test]
    fn no_command_defaults_to_interactive() {
        let cli = Cli::try_parse_from(["sdk"]).unwrap();
        assert!(!cli.print);
        assert!(cli.prompt.is_none());
    }

    #[test]
    fn parses_headless_prompt() {
        for args in [
            vec!["sdk", "-p", "Explain this project"],
            vec!["sdk", "--print", "Explain this project"],
            vec!["sdk", "Explain this project", "-p"],
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(cli.print);
            assert_eq!(cli.prompt.as_deref(), Some("Explain this project"));
        }
    }

    #[test]
    fn print_requires_a_prompt_argument() {
        assert!(Cli::try_parse_from(["sdk", "-p"]).is_err());
    }

    #[test]
    fn empty_and_whitespace_prompt_arguments_are_preserved() {
        for prompt in ["", " \n"] {
            let cli = Cli::try_parse_from(["sdk", "-p", prompt]).unwrap();
            assert_eq!(cli.prompt.as_deref(), Some(prompt));
        }
    }

    #[test]
    fn positional_prompt_defaults_to_interactive() {
        let cli = Cli::try_parse_from(["sdk", "Explain this project"]).unwrap();
        assert!(!cli.print);
        assert_eq!(cli.prompt.as_deref(), Some("Explain this project"));
    }

    #[test]
    fn dash_is_a_literal_prompt_not_stdin() {
        let cli = Cli::try_parse_from(["sdk", "-p", "-"]).unwrap();
        assert_eq!(cli.prompt.as_deref(), Some("-"));
    }

    #[test]
    fn output_formats_require_print() {
        for (value, expected) in [
            ("text", OutputFormat::Text),
            ("json", OutputFormat::Json),
            ("stream-json", OutputFormat::StreamJson),
        ] {
            let cli =
                Cli::try_parse_from(["sdk", "-p", "hello", "--output-format", value]).unwrap();
            assert_eq!(cli.output_format, expected);
        }
        assert!(Cli::try_parse_from(["sdk", "--output-format", "json"]).is_err());
        assert!(Cli::try_parse_from(["sdk", "--output-format", "stream-json"]).is_err());
        assert!(Cli::try_parse_from(["sdk", "-p", "hello", "--output-format", "unknown"]).is_err());
    }

    #[test]
    fn parses_model_and_provider_for_both_modes() {
        for print in [false, true] {
            let mut args = vec![
                "sdk",
                "hello",
                "--provider",
                "anthropic",
                "--model",
                "claude-model",
            ];
            if print {
                args.push("-p");
            }
            let cli = Cli::try_parse_from(args).unwrap();
            assert_eq!(cli.provider, Some(ProviderId::Anthropic));
            assert_eq!(cli.model.as_deref(), Some("claude-model"));
            assert_eq!(cli.print, print);
        }
        let cli = Cli::try_parse_from(["sdk", "-m", "model"]).unwrap();
        assert_eq!(cli.model.as_deref(), Some("model"));
    }

    #[test]
    fn rejects_unsupported_or_missing_provider_values() {
        assert!(Cli::try_parse_from(["sdk", "--provider", "unsupported"]).is_err());
        assert!(Cli::try_parse_from(["sdk", "--provider"]).is_err());
        assert!(Cli::try_parse_from(["sdk", "--model"]).is_err());
    }

    #[test]
    fn help_and_version_exit_successfully() {
        for flag in ["--help", "--version"] {
            assert_eq!(
                Cli::try_parse_from(["sdk", flag]).unwrap_err().exit_code(),
                0
            );
        }
    }
}
