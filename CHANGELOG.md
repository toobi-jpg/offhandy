# Changelog

The versions follow [Semantic Versioning](https://semver.org). Before 1.0, a new minor version can change commands.

## 0.1.0

The first public version.

- Websites in a browser of its own (Chrome, Edge or Brave), by the names of the controls, in the background.
- Windows apps through UI Automation and window messages, in the background. `--start` opens them behind your windows, by name or by the path of a program, a document or a folder. `--front` shows a window to you.
- `edge`, `chrome` and `brave`: a window in the user's own browser, for sites that need their sign-in.
- `hands`: the real mouse and keyboard for apps without names. Off until the user switches it on.
- `mcp`: a server for programs that use MCP.
- `doctor`: says whether the PC has what Offhandy needs.
- Apps that draw everything themselves: `--click`, `--wait`, `--read` and `--list` also find a text in the picture of the window. When nothing has the name, the answer has the picture, and `--click "NAME=X,Y"` remembers a place in it for later sessions.
- A live view of each step at the window, and in the chat of Claude Code.
- Notes for later sessions: Offhandy keeps the steps that worked in an app, without what was typed, and an agent can save notes on apps and websites.
- Steps for context menus, double clicks, dragging, the size of a window, the clipboard, tabs and the history of a page.
- `config`: the settings `order`, `browser`, `own-browser`, `learn` and `view`.
- A plugin for Claude Code, Codex and Antigravity with a tool and a skill, and for Claude Code also an agent for `hands`. The tests for the skill are in the repository.
