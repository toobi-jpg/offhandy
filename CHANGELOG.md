# Changelog

The versions follow [Semantic Versioning](https://semver.org). Before 1.0, a new minor version can change commands.

## Unreleased

- `--open` with the address of a file says at once where the file is saved, or that its download broke off. On a fast PC only the next command said it.

## 0.2.0

- In your own Chrome, Edge or Brave it can now work while you use that browser, with all the steps of its own browser. Switch on remote debugging once in `chrome://inspect/#remote-debugging`, and press Allow when the browser asks. [SECURITY.md](SECURITY.md#your-own-edge-chrome-and-brave) says what that opens.
- For a usual shortcut that only the real keyboard can press in an app, such as ctrl+c, the answer names the button that does the same.
- The Settings of Windows no longer hang when they start while nobody uses the PC, and they no longer stay in front of your windows.
- A file dialog that a step opens no longer stays in front of your windows when you are away from the PC.
- You choose where it works: automatically, in the background, or in front where you can watch. The agent asks once, before its first job, and `offhandy config where` changes it. Say "in the background" in a request, and it counts for that job.
- An app that you have minimized stays minimized while an agent works in it. It came up on the side screen, and your windows there moved.
- `--set` waits while you type in a number field of the app in front. A field that tells Windows its limits was changed at once.
- `--faults` and `--fixed` take 3 s and not 10 when the list is on a PC that is off.
- In your own Chrome, Edge and Brave it now also types on sign-in pages. As in Offhandy's own browser, only the password fields are refused.
- On a busy PC a step looks up to 60 s for a row in a long list, and not only 20 s, when the look will be at the end of the list by then.
- `--sign-in` says that an open tab in Offhandy's browser is yours, also while another session works in an app. It blamed that session.
- In Claude Code the steps stand in a bar above the prompt, and no longer in the chat. Click the bar to see them all. Its hand holds a cursor, and lets it go while Offhandy works. Red is only for a failure with which the job ended: when the agent found another way, the failed step is a quiet line.
- The live view has the same new hand. It comes up behind the window with the cursor, opens when there is something to click, and takes the cursor back at the end.
- When a step works in a menu or a dialog of an app, the one hand stays on the main window. A second one came up in the corner of the screen.
- The live view no longer shows the card with the steps. `offhandy config steps on` brings it back.
- When a window of a job would cover your windows on the side screen, or `--front` the one in front of you, the screen is split: yours go to the left part, and get their old place back when the window of the job has gone.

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
