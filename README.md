# Personal Chat

Personal Chat v0.8.1 is a private, single-user chat client built with Tauri 2, Svelte, TypeScript, Rust and SQLite. It supports OpenRouter and OpenAI Direct as separate providers. Conversations, assistants, folders, settings, usage, attachments and web provenance are stored locally. Navigation uses one collapsible sidebar beside the chat on desktop and the same sidebar as a drawer on mobile. See the [v0.8.1 corrective release record](docs/v0.8.1-post-audit-hardening.md), [v0.8 UX and performance record](docs/v0.8-ux-performance-hardening.md), [v0.7 web access record](docs/v0.7-web-access.md), [v0.6 attachments and branching record](docs/v0.6-attachments-and-branching.md), [v0.5.2 correction record](docs/v0.5.2-corrections.md), [v0.5.1 polish record](docs/v0.5.1-polish.md), [v0.5 navigation record](docs/v0.5-navigation.md), [v0.4 model intelligence and cost accounting record](docs/v0.4-model-intelligence.md), [v0.3 engineering audit](docs/v0.3-audit.md), [v0.3.1 hardening record](docs/v0.3.1-hardening.md) and [v0.2 specification](docs/v0.2-spec.md).

## Set up and use

Install Node.js 20.19+ or 22.12+, Corepack/pnpm 10, stable Rust/Cargo, and the [Tauri desktop prerequisites](https://v2.tauri.app/start/prerequisites/) for your system. On Ubuntu/Debian, WebKitGTK development packages are required.

```sh
corepack enable
pnpm install --frozen-lockfile
pnpm tauri dev
```

Open **Settings → Providers** and add an OpenRouter key, an OpenAI API key, or both. Save, then refresh each configured provider's model catalogue. Keys are independent and are never displayed again after saving. The model picker labels each route, so `OpenAI Direct · gpt-…` sends to OpenAI's Responses API, while `OpenRouter · openai/gpt-…` sends to OpenRouter's Chat Completions API. These routes have separate keys, catalogues and usage records.

Use **New chat** for an ordinary conversation without an assistant. It uses global personal instructions and the selected provider/model. The most recent ordinary-chat route is remembered. Create a custom assistant when you want additional instructions and default model/settings. Chats opened from an assistant inherit its defaults; changing a chat does not edit the assistant. A new chat remains unsaved until its first user message. Unsaved chats and drafts survive switching chats during the session, but not an application restart. Deleting an assistant normally keeps its conversations as ordinary chats; a separate action deletes both after typed confirmation.

Use **Attach files** for PDF, UTF-8 TXT/Markdown, PNG, JPEG, WEBP or non-animated GIF. Select up to 8 files, at most 10 MiB each and 20 MiB combined; text files are limited to 256 KiB. Remove cards before sending if needed. Selecting files stays local; Send copies originals into app-owned storage and transmits the complete relevant history. Images require a verified compatible model. Older image/PDF input can block Send after a model switch; choose a compatible route rather than losing that history. OpenRouter PDFs explicitly use native handling or its documented free parser; paid OCR is disabled. Model inference can still incur charges.

Desktop also accepts supported files dropped onto the composer and pasted clipboard images. Click a saved attachment for an in-app preview: full image, Markdown/text with a raw view, or PDF where the device provides a built-in viewer. User and assistant messages support sanitised Markdown, highlighted code and mathematics with `\(...\)` and `\[...\]`; `$$...$$` and conservative `$...$` expressions are also supported. Completed text, links, citations and code copying become usable before deferred syntax highlighting and maths typesetting. Copy preserves the original message text.

Use **Web: Off / Auto** in the chat header to make hosted web tools available for a conversation. Web starts Off; Auto lets the model decide whether current information is useful. It may send search queries to the provider and its search engine. An incompatible model leaves Auto visible and blocks Send; choose a compatible model or explicitly select Off. **Settings → Web access** selects OpenRouter's search engine and a maximum of 1, 3 or 5 web tool calls per response, defaulting to Auto and 3. A response shows Web only when metadata establishes actual use. Click inline citations or expand **Sources** for title/domain links. Token counts and accounting explanations are available through **Request details**; unusual or incomplete costs also expose **Cost details**. The app does not automatically retrieve source pages.

The composer grows with your draft. Enter sends; Shift+Enter inserts a newline. You can write the next conversation-specific draft while a response generates; it is not automatically queued. Stop applies to provider generation, while attachment preparation has a separate status. Scroll upwards to read without being pulled to the bottom, then use **Jump to latest** to resume following. Long conversations open with the latest 120 messages; scroll upwards or use **Load earlier messages** to read older pages. Loading history preserves your reading position and does not truncate provider context.

Use **Ctrl/Cmd+K** for commands, **Ctrl/Cmd+B** to toggle navigation, **Ctrl/Cmd+Shift+F** to search and **Ctrl/Cmd+N** for a new chat outside text fields. Local full-text search covers titles, message text, attachment filenames, assistant names and folder names. Technical punctuation is also searched literally. A message result opens a bounded window around the matching turn, focuses it and briefly labels it **Search match**. Older and newer history remains available from that window. Model selection shows compact rows and recently selected routes; exact IDs, capabilities and pricing provenance remain in **Model details**.

Use **Branch from here** on a saved user or assistant message to open a new conversation containing history through that point. It inherits the assistant, folder, route, generation settings and web mode, starts unpinned/unarchived, shares attachment files safely and leaves the source unchanged. Copied citations and sources survive deletion of the original conversation. Copied history does not duplicate Usage or search charges. Branching is disabled while the source is generating.

The SQLite database is at `personal-chat.sqlite3` in Tauri's application data directory (typically `${XDG_DATA_HOME:-~/.local/share}/dev.jhonatan.personalchat/` on Linux and app-private storage on Android). Existing v0.1 data is migrated automatically. The database and local attachments are not encrypted; protect it with normal device and account controls. OpenAI Direct requests use `store: false` and reconstruct history from local messages. Chat content and relevant attachments are sent to the selected provider for inference. Changing providers and sending a later turn can transmit previously attached files to that provider; retention follows the selected API route. OpenAI Direct returns token usage but normally no provider-calculated USD request cost. For documented models with sufficient usage and a known processing tier, Personal Chat saves a local cost estimate using a snapshot of official pricing. OpenRouter-reported costs remain distinct. Usage and monthly budget totals count reported plus estimated costs and flag unknown amounts.

Appearance preferences in **Settings → General & appearance** apply immediately and are stored on this device in `localStorage` under `personal-chat-appearance-v1`, separately from SQLite provider settings and personal instructions. Choose System, Light or Dark, a chat text size and a reading width. System follows the device colour scheme. **Usage** shows the selected conversation, Today or This month using the device's local calendar, with reported/estimated costs, cache breakdowns, web statistics and a monthly budget indicator. Known cost components count once; unknown amounts make the accounted total incomplete. OpenAI estimates use actual billable search actions. An OpenRouter reported total already includes web charges; an unavailable web split is left inseparable. Conversation maintenance actions are under **More**; folders remain in the navigation sidebar.

## Build and verify

```sh
pnpm check
pnpm test:frontend
pnpm format:check
pnpm build
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo clippy --all-targets --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo check --manifest-path src-tauri/Cargo.toml
pnpm tauri build
```

For Android, install the Android SDK, NDK and JDK as described in the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/#android), add the Android Rust targets, then run:

```sh
pnpm tauri android build --debug --apk --target aarch64
```

The generated Android project is in `src-tauri/gen/android`. Automated and browser fixture tests make no paid provider requests. Android build/device verification requires an available JDK, SDK and NDK; see the [v0.8 record](docs/v0.8-ux-performance-hardening.md#verification-and-limitations) for historical verification limits; the [v0.8.1 record](docs/v0.8.1-post-audit-hardening.md) records current checks and the credential-storage follow-up before 1.0.
