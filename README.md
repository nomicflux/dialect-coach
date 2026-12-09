# Repository Guidelines

## Run your own copy

To run Dialect Coach on your own Mac, with your own accounts and keys, follow [SETUP.md](SETUP.md).

## Project Structure & Module Organization
- `shared/` exposes serde-ready models, dialect enums, and logic reused by backend and frontend crates.
- `backend/` contains the Axum WebSocket server plus AI services; keep runtime config like `.env` and tracing filters at the repo root.
- `frontend/` is the Yew + Trunk WASM client (`frontend/src` for components, `frontend/static` for assets).
- `corpus-processor/` provides the CLI for processing dialect corpora; raw text lives under `corpus-data/` and staged exports under `corpus-downloads/`.

## Build, Test, and Development Commands
- `cargo build` (root) compiles the workspace (`shared`, `frontend`, `backend`); add `--release` before publishing artifacts. `corpus-processor` is excluded from the workspace and builds from its own directory.
- The app runs as the Docker Compose stack in `docker-compose.yml`: frontend at `http://localhost:8080`, backend at `http://localhost:3000` (health probe at `/health`), plus Postgres. `bin/startup` builds the images defined in `docker-bake.hcl` (`docker buildx bake`) and starts the stack (`docker compose up`), logging to `server_startup.log`. The stack runs those images, so a code change reaches it only through a rebuilt image: `docker buildx bake frontend` (or `backend`), then `docker compose up -d frontend` (or `backend`).
- Outside Docker, `cargo run --bin backend` (from the repo root, where it reads `config/config.yaml`) starts the WebSocket API, and `cd frontend && trunk serve` launches the development UI and re-builds on change. They use the same ports, 3000 and 8080, as the stack's backend and frontend.
- `cd corpus-processor && cargo run -- process --language arabic --dialect arabic_egyptian --input ../corpus-data/arabic-egyptian --output processed` writes `processed/arabic_egyptian_enriched.jsonl`; `cargo run -- upload --input processed/arabic_egyptian_enriched.jsonl` syncs it to Qdrant. The processor is a separate tool with its own settings: `corpus-processor/config/config.yaml` (the tagging model), overridden by an uncommitted `corpus-processor/config/local.yaml` written the same way; `--config` chooses another file. `cargo run -- list` prints the dialect IDs. The upload (and other Qdrant commands) require `QDRANT_URL` in `.env` or via the `--url` flag. `bin/load-corpus <language> <dialect> <input>` runs both steps.

## Running with Ollama in Docker

The local Compose overlay selects `qwen3.8:27b-q4_K_M` for the backend's LLM calls, including OCR. It uses the existing frontend, database, and Docker network. Set model tags in `config.ollama.yaml` and keep the model files in the Compose volume.

For the 36 GiB Apple Silicon host, allocate 28 GiB to the existing Colima profile. Restarting Colima briefly interrupts its Docker workloads.

```sh
colima stop && colima start --memory 28 --cpus 8
```

From the repository root, build the backend image and download the model before starting the application.

```sh
docker buildx bake backend
docker compose -f docker-compose.yml -f docker-compose.ollama.yml up -d ollama
docker compose -f docker-compose.yml -f docker-compose.ollama.yml exec ollama ollama pull qwen3.8:27b-q4_K_M
docker compose -f docker-compose.yml -f docker-compose.ollama.yml up -d
```

The frontend opens at [http://localhost:8080](http://localhost:8080). The Ollama container defaults to a 22 GiB memory limit, an 8,192-token context, and a 1 GiB llama.cpp prompt cache. The local OCR channel gives vision requests up to 300 seconds to finish, including model startup. Set `request_timeout_seconds` on a channel to tune its deadline for the runtime and hardware. The backend reads the existing PostgreSQL, Qdrant, and authentication settings.

## Processing corpora with Qwen on Apple Silicon

Use `config.corpus.ollama.yaml` with native Ollama to run Qwen on Metal. The Linux Ollama container in Colima uses the CPU on this host.

This host has Ollama 0.40.17 installed at `~/.local/share/dialect-coach/ollama-0.40.17/` and the unchanged `qwen3.8:27b-q4_K_M` weights in `~/.ollama/models/`. Stop Colima during the corpus batch to release its memory, then start the native server in a separate terminal:

```sh
colima stop default
env -u LLAMA_ARG_LOAD_MODE -u LLAMA_ARG_REPACK -u OLLAMA_LLM_LIBRARY \
  OLLAMA_HOST=127.0.0.1:11435 OLLAMA_MODELS="$HOME/.ollama/models" OLLAMA_NO_CLOUD=1 \
  OLLAMA_CONTEXT_LENGTH=8192 OLLAMA_FLASH_ATTENTION=1 \
  OLLAMA_MAX_LOADED_MODELS=1 OLLAMA_NUM_PARALLEL=1 LLAMA_ARG_CACHE_RAM=1024 \
  "$HOME/.local/share/dialect-coach/ollama-0.40.17/ollama" serve
```

From the repository root, substitute your input path and language/dialect:

```sh
cargo run --manifest-path corpus-processor/Cargo.toml -- process \
  --config config.corpus.ollama.yaml --language japanese --dialect japanese_tokyo \
  --input /path/to/corpus.txt --output processed
```

After the batch, stop the native server with Ctrl-C, then restore this host's Colima and Ollama container:

```sh
colima start default --activate=false --save-config=false
docker --context colima start dialect-coach-ollama-1
```

The confirmed single-chunk sample took 52.28 seconds for extraction, including Qwen loading, versus 144.77 seconds for the corrected CPU run (205.56 seconds in the original run). The full command took 96.73 seconds including an 18.56-second build and embedding initialization; it exported one record with three 768-dimensional vectors. This is one measured sample, not a batch throughput measurement.

## Coding Style & Naming Conventions
- Run `cargo fmt` and `cargo clippy --all-targets --all-features` before committing; CI expects Rust 2024 defaults and zero warnings.
- Files and modules use snake_case (e.g., `agent_service.rs`), public types PascalCase (`TeachingMode`), and constants SCREAMING_SNAKE_CASE.
- Prefer explicit `anyhow::Result` returns, instrument async paths with `tracing`, and keep Yew hooks small, composable functions.

## Testing Guidelines
- `cargo test` covers the workspace crates; scope to `cargo test -p dialect-coach-backend` or `cargo test -p dialect-coach-shared` for targeted runs. `cd corpus-processor && cargo test` covers the corpus processor.
- Integration specs live under `backend/tests/` and workspace-level checks such as `test_unicode_safety.rs`; mirror the `{module}_tests` naming style.
- Exercise the WebSocket manually with `websocat ws://localhost:3000/ws` and the sample `ClientEnvelope` request from `DEVELOPER_GUIDE.md` before PR submission. Every request, reply and usage push travels over this one connection; a reply carries its request's `id`.

## Commit & Pull Request Guidelines
- Follow the concise, imperative commit summaries visible in `git log` (e.g., `"Document provider support"`); wrap detailed explanations in the body when behavior changes.
- PRs must link the tracking issue, outline backend/frontend/corpus impact, call out env vars or datasets touched, and include screenshots or console transcripts for UI/CLI changes.
- Verify `cargo fmt`, `cargo clippy`, relevant `cargo test` targets, and any trunk builds before requesting review.

## Environment & Security Notes
- Store all secrets and instance-specific config in a root `.env` (gitignored); never commit secrets or corpus exports.
- `.env.example` lists every variable the code reads, marked required or optional. `QDRANT_URL` and `QDRANT_API_KEY` are needed only when `qdrant.enabled` is true; `ELEVEN_LABS_API_KEY` only when `tts.eleven_labs.enabled` is true.
- `docker-compose.yml` reads `POSTGRES_USER`, `POSTGRES_PASSWORD`, and `POSTGRES_DB` from `.env` for the local Postgres instance.
- `config/config.yaml` holds only non-sensitive configuration (server bind address, LLM model names, TTS settings, rate limits, and the `qdrant.enabled` and `tts.eleven_labs.enabled` switches, both off). An uncommitted `config/local.yaml`, written the same way, overrides any of its values on this machine; the backend and admin tool apply it.
- Treat resources inside `corpus-data/` and `corpus-downloads/` as licensed assets—share only processed outputs and keep raw sources in approved storage.
- DO NOT use large blocks or entire files as TargetContent for editing tools. EVen the SLIGHTEST change to newlines and
  formatting makes it impossible for the user to properly review changes.
