<p align="center">
  <img src="public/brand/png/banner-1280x320.png" alt="Dumbass — ships anyway" width="100%">
</p>

Dumbass helps you explore and change code from an interactive terminal UI or
from a single command. It can read and edit files, write new ones, and run shell
commands in your project.

<p align="center">
  <img src="public/screenshot.png" alt="Dumbass terminal interface" width="100%">
</p>

[Install](#install) · [Get started](#get-started) · [Configuration](#configuration)

## Why Dumbass?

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

The installer puts `dumbass` in `~/.local/bin`. Windows isn’t supported by the
installer yet. To build from source, install
[Rust](https://www.rust-lang.org/tools/install), then run:

```sh
cargo install --git https://github.com/shehab299/Rusty.git
```

## Get started

Launch the UI

```sh
dumbass
dumbass "Take a look at this project"
```

In the UI, `/connect` sets up a provider and `/models` lets you choose a model.

For running in headless mode:

```sh
dumbass -p "Summarize this project"
dumbass -p "Summarize this project" --output-format json
```


## Configuration

Dumbass stores configuration and sessions in `~/.dumbass/`. Provider keys can be
set in the UI or supplied through environment variables, for example:

```sh
export DUMBASS__PROVIDER__OPENAI__API_KEY="your-api-key"
```

## Contributing

Before submitting a change, run:

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

Licensed under [Apache-2.0](LICENSE).
