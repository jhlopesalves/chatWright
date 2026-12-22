# ChatWright

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="public/branding/chatwright-lockup-dark.svg">
  <img src="public/branding/chatwright-lockup-light.svg" alt="ChatWright" width="300">
</picture>

**A local-first AI chat client with the freedom to choose your models.**

ChatWright brings OpenAI and OpenRouter models into one desktop application. Explore models, organise conversations, work with documents, and use dedicated tools for studying, coding and visualising ideas — with your conversation history stored on your own device.

![Status](https://img.shields.io/badge/status-alpha-666666)
[![CI](https://github.com/jhlopesalves/chatWright/actions/workflows/ci.yml/badge.svg)](https://github.com/jhlopesalves/chatWright/actions/workflows/ci.yml)

![ChatWright desktop showing conversation history, rendered mathematics, a table and highlighted Python code](assets/screenshots/chatwright-main-light.png)

_Screenshots use offline demonstration data in the Linux desktop application._

## Features

- **Choose your models.** Connect OpenAI and OpenRouter using your own API keys. Browse model capabilities, context windows and pricing in the Model Explorer.
- **Keep conversations organised.** Use folders, search, archives and conversation branching to manage your chat history.
- **Work with files.** Attach documents, spreadsheets, presentations, images and code files to your conversations.
- **Study and visualise.** Enable Study mode for interactive exercises and guided learning, or Visual mode for charts, diagrams and interactive explanations.
- **Explore interactive content.** Preview, edit and run HTML-based Artifacts in an isolated environment.
- **Understand your usage.** Review token consumption and available cost estimates across providers.

ChatWright also supports Markdown, mathematical notation, syntax-highlighted code and provider-supported web access. Some capabilities depend on the selected model.

<details>
<summary>Model Explorer</summary>

![Model Explorer with provider filters, cached model listings, capabilities and token pricing](assets/screenshots/chatwright-model-explorer-light.png)

</details>

<details>
<summary>Study and Visual</summary>

![A native chart comparing synthetic corpus frequencies alongside an interactive learning checkpoint](assets/screenshots/chatwright-study-visual-light.png)

</details>

## Getting started

ChatWright is currently in alpha. Official installers are not yet available; for now, you can run the desktop application from source.

### 1. Run ChatWright

You'll need Node.js, pnpm, Rust and the [Tauri system prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system. The repository records the required toolchain versions.

Clone the repository and run:

```bash
git clone https://github.com/jhlopesalves/chatWright.git
cd chatWright
corepack enable
pnpm install --frozen-lockfile
pnpm tauri dev
```

### 2. Connect a provider

Open **Settings → Providers** and enter an API key from [OpenAI](https://platform.openai.com/) or [OpenRouter](https://openrouter.ai/).

Refresh the model catalogue, choose a model and start chatting.

ChatWright does not include an AI subscription. API usage may incur charges from your chosen provider.

### 3. Explore the tools

Use the **+** menu beside the message composer to attach files or enable Study, Visual or Web functionality.

Study and Visual modes can be combined and apply to the current message. The Model Explorer lets you discover models and inspect their capabilities before choosing one.

## Privacy and data

ChatWright stores conversations, attachments and application data locally in SQLite. It does not require a ChatWright account or a ChatWright-hosted server.

When you send a message, the relevant conversation content and attachments are transmitted to your selected AI provider for processing. The provider's own privacy and retention policies apply.

**Current alpha limitation:** API keys are stored in plaintext in the local database, and conversation data is not encrypted by ChatWright. Secure credential storage is planned before wider distribution.

Cross-device synchronisation is also planned but is not currently available.

## Under the hood

ChatWright is built with **Rust, Tauri 2, Svelte 5, TypeScript and SQLite**.

Rust handles persistence, provider communication, file processing and local tools. Svelte powers the interface, while Tauri connects the frontend to the native application.

The application uses separate adapters for OpenAI and OpenRouter, with a shared conversation and tool-execution foundation.

## Development

To work on ChatWright, use the setup instructions above.

```bash
pnpm verify       # Run frontend and Rust checks
pnpm tauri build  # Build desktop application packages
```

The codebase is organised around `src/` for the frontend, `src-tauri/` for the Rust backend and `tests/` for automated checks.

Development currently focuses on Linux. Android support is under development and has not yet completed device validation.

See [Android release APKs](ANDROID_RELEASE.md) for local release signing, APK verification and installation with existing data preserved.

ChatWright is an evolving personal project. Its interfaces, features and internal architecture may change during the alpha stage.

## Licence

ChatWright is released under the [MIT Licence](LICENSE). Bundled fonts and KaTeX keep their own licences, listed in [NOTICE.md](NOTICE.md).
