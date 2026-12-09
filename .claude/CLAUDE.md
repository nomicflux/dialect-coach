# Dialect Coach - Project-Specific Guidelines

## Architecture Overview

**Workspace Structure:**
- `shared/` - Common types and business logic (Message, Dialect, Session, AgentResponse, etc.)
- `backend/` - Axum WebSocket server + AI agent service
- `frontend/` - Yew WASM application
- `corpus-processor/` - CLI tool for dialect data management

**Key Data Types:**
- `Message` - Chat message with `content: AgentResponse`
- `AgentResponse` - Wrapper struct with `response: String` field
- `Dialect` - Enum of supported language variants
- `ChatSession` - Session management with message history

## Development Workflow

**Before any work:**
1. Check if planning doc exists in docs/current-plans/
2. Consider your available tools - which is most appropriate for this task?
3. For architecture or multi-file changes: Create/update planning doc first

**When changing shared types (Message, Dialect, etc.):**
- These types are used across all three crates
- Changes affect: shared code, backend, frontend, and tests in all crates
- Document the scope before making changes

**Testing:**
- Tests exist in all three crates
- Type changes require updating test constructors
- 100% test pass rate required

**Checking a UI feature requires visual confirmation. No exceptions.**
Look at the rendered result in a browser as part of every UI check. The only
excuse is having literally no access to any view. Measurements, computed
styles, bounding boxes, `scrollWidth`, passing tests, and a successful deploy
are annotations on a screenshot - none of them is the check, and none may
stand in for it. A number that reads clean while the pixels are wrong is the
normal case, not the rare one: a rope whose bounding box reported
`clippedLeft: false` was rendering cut flat at the viewport edge.

## Build Commands

```bash
cargo check    # Check all crates
cargo test     # Run library
```

## Running the App

The app runs as the Docker Compose stack in `docker-compose.yml`, on Colima:
frontend (nginx) at http://localhost:8080, backend at http://localhost:3000,
plus postgres. Compose runs prebuilt images defined in `docker-bake.hcl`.

- `docker ps` shows whether the stack is up. `lsof` lists ports 8080 and 3000
  under `ssh` (the Colima port forward), not under the app's name.
- `bin/startup` builds every image (`docker buildx bake`) and starts the stack
  (`docker compose up`), logging to `server_startup.log`.
- A code change reaches the running app only through a rebuilt image. Builds
  in the checkout (`cargo`, `trunk`) leave the running app unchanged.
- The Ollama overlay is documented in README.md.
- The first navigate of any visual check is to http://localhost.:8080. A tool call to http://localhost:8080 never appears in a visual check.

## Before Running Anything

Read README.md, AGENTS.md, docs/LESSONS_LEARNED.md, bin/startup,
docker-compose.yml and docker-bake.hcl in full before the first command
that starts, builds or deploys the app.

Find out whether the app is already running before starting anything:
`docker ps` lists the Compose stack, and on Colima, `lsof` shows its
forwarded ports under `ssh`. When it is running, work against it: rebuild
and recreate only the service you changed, then hard-reload the browser
before looking, since the browser can serve a cached index.html that points
at the previous build.

## The User's Data Is Real

Every conversation, activity and goal in the running app belongs to the user.
Some changes cannot be undone; a completed activity goal cannot be
uncompleted. A visual check reads the screen only: send no messages, and
start, edit or end nothing, in the user's conversations. When a check needs
the app to act, ask the user how to produce that state first.

## The Working Tree Is Shared

The working tree is the base. Build, test, commit and deploy on it as it stands. Commits name the paths this work touched (git commit -- <paths>) and include those files as they stand. No step in this repo's workflow stops or asks over uncommitted changes.

## When a Command Fails

Running tools is your responsibility. Read the full output of every failure.

When a command that should work, according to the repo's docs and code,
fails in a way they do not explain, raise it with the user.

When the failure is your own misuse of a tool (wrong flags, wrong directory,
a guessed command, a command you ran without reading how it is used), correct
it yourself and leave the user out of it: read the docs or code that say how
the command is used, then run the documented form.

## Code Modification Rules

### CRITICAL: Modify Existing Code In Place - Never Create Parallel Implementations

When asked to change how existing functionality works:

**ALWAYS:**
1. **Modify the existing function in place** - change its implementation, signature, return type as needed
2. **Update ALL callers in the same phase** - if signature changes, every callsite must be updated
3. **Update ALL tests for that function** - tests must reflect the new behavior
4. **Delete any code made obsolete by the changes**

**NEVER:**
1. Create a new function with a similar name/purpose alongside the old one
2. Leave old implementations "for compatibility" or "for tests"
3. Allow old and new versions to coexist
4. Update only some callers to use new version while leaving others on old

**Red Flags - If you see these, you're doing it wrong:**
- Creating functions like `foo_v2()`, `new_foo()`, `foo_completion()` when `foo()` already exists
- Compiler warnings about unused functions that were previously in use
- Two functions that do similar things with different APIs (e.g., `retry_chat_call` and `retry_completion_call`)
- Thinking "I'll create new version and update callers later"

**The Principle:**
Code evolves in place. When requirements change, existing code adapts. Rewriting alongside existing code creates divergent implementations, abandoned tests, and technical debt.

**Exception:**
The ONLY time to create a new function is when adding genuinely NEW functionality that doesn't replace anything existing.

## General Instructions

- You are responsible for everything in all relevent CLAUDE.md files. You will be tested on material in them. Failure to
  address anything in any CLAUDE.md file will be grounds for termination.
