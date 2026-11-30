<p align="center">
  <img src="public/logo.svg" alt="Sandeed logo" width="160">
</p>

<h1 align="center">Sandeed</h1>

<p align="center"><strong>A coding agent for your terminal.</strong></p>

Sandeed helps you explore and change code from an interactive terminal UI or
from a single command. It can read and edit files, write new ones, and run shell
commands in your project.

<p align="center">
  <img src="public/screenshot.png" alt="Sandeed terminal interface" width="100%">
</p>

[Install](#install) · [Get started](#get-started) · [Configuration](#configuration)

## Why Sandeed?

- **Stay in the terminal.** Work in an interactive UI, with saved sessions to
  pick up where you left off.
- **Use your model provider.** Connect OpenAI, OpenRouter, or Anthropic, then
  choose a model in the app.
- **Fits into scripts too.** Run one prompt and get text, JSON, or streaming JSON
  output.

## Install

On Linux or macOS (x86_64 and ARM64):

```sh
curl -fsSL https://raw.githubusercontent.com/shehab299/Rusty/main/scripts/install.sh | sh
```

The installer puts `sandeed` in `~/.local/bin`. Windows isn’t supported by the
installer yet. To build from source, install
[Rust](https://www.rust-lang.org/tools/install), then run:

```sh
cargo install --git https://github.com/shehab299/Rusty.git
```

## Get started

Launch the UI

```sh
sandeed
sandeed "Take a look at this project"
```

In the UI, `/connect` sets up a provider and `/models` lets you choose a model.

For running in headless mode:

```sh
sandeed -p "Summarize this project"
sandeed -p "Summarize this project" --output-format json
```


## Configuration

Sandeed stores configuration and sessions in `~/.sandeed/`. Provider keys can be
set in the UI or supplied through environment variables, for example:

```sh
export SANDEED__PROVIDER__OPENAI__API_KEY="your-api-key"
```

## Contributing

Before submitting a change, run:

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

Licensed under [Apache-2.0](LICENSE).
