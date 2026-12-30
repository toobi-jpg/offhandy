# Offhandy: notes for agents that change this code

Do you want to install or use Offhandy? Then read [docs/for-agents.md](docs/for-agents.md).

## What is where

| Folder | Content |
|---|---|
| `src/client.rs` | The command: passes its arguments to the engine and prints the answer |
| `src/engine/` | The engine: websites over the DevTools protocol. Their steps are in `steps.rs` and `steps/`: `find.rs` (a control by its name), `mouse.rs`, `fields.rs`, `list.rs` |
| `src/engine/app/` | The same for desktop apps and the user's own browsers. Their steps are in `steps.rs` and `steps/`: `find.rs`, `click.rs`, `fields.rs`. The others have files of their own, such as `drag.rs` |
| `src/hands/` | The real mouse and keyboard |
| `src/view/` | The live view: frame, card and second cursor |
| `src/name.rs` | The name of the product |
| `skills/`, `agents/`, `.claude-plugin/` | The plugin for Claude Code |
| `hooks/`, `types/` | The bar with the steps above the prompt of Claude Code. Test: `claude plugin test .` |
| `evals/` | Tests for the skill |
| `tests/` | End-to-end tests in Python |
| `benchmarks/` | The benchmark |
| `docs/design.md` | How it works and why. Read the part that you change |

## Commands

```bash
python tests/all.py                           # all that a pull request needs: format, lints, unit tests, build, all suites
python tests/all.py app:rows_.* web:click_.*  # a build, and only these cases. The suites are app, web, mcp and view
powershell -ExecutionPolicy Bypass -File scripts/build.ps1     # the program for users. It takes no orders from the tests
claude plugin validate . --strict
```

The tests run on Windows desktops that no screen shows.

## A new step

1. `STEPS` in `src/engine/args.rs` and in `hooks/calls.ts`.
2. `src/engine/run.rs`: `ACTIONS`, `LOADS` or `LOOKS`, its words for the live view in `words` (without them the card says "Type in"), its kind behind the call of `words`, and `one`.
3. For apps: `ACTIONS` and `looked` in `src/engine/app/mod.rs`, `looks` and `one` in `src/engine/app/steps.rs`, and for a step that changes something `step` in `src/engine/app/worked.rs`: without a line there, the jobs that Offhandy keeps lack this step, and no error says so.
4. `KINDS` in `src/engine/faults.rs`: an error that is not there never gets into the list of faults.
5. `src/help.txt`, `src/tool.txt`, and the skill.

## Rules

- The rules of the product stand in [CONTRIBUTING.md](CONTRIBUTING.md). The first one: never take the user's mouse, keyboard or front window. No `SendInput`, `SetForegroundWindow` or `AttachThreadInput` outside `src/hands/`, except the one place that gives the front window back, and brings a window there for `--front`.
- Every fix gets a test that fails without it.
- When you change a step or a message, change `src/help.txt`, the skill and its references too. The skill quotes messages of the program.
- The version stands in `Cargo.toml` (`cargo build` puts it into `Cargo.lock`) and `.claude-plugin/plugin.json`. `marketplace.json` comes from the release.
- Nothing personal in code, tests, pictures or commit messages: no user names, folders of a real PC, addresses or tokens.
- Write short comments that say why. Write the least code that solves the problem.
