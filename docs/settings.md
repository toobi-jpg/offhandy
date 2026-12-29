# Settings

Tell your agent what you want, such as "Offhandy should use my Edge". Or do it yourself in a terminal: `offhandy config` lists the settings, and `offhandy config KEY VALUE` sets one.

With a plugin, your terminal does not know the command `offhandy`, so ask the agent. It needs a shell for this, because the MCP tool changes no settings.

| Key | Values | What it decides |
|---|---|---|
| `order` | `offhandy, built-in` or `built-in, offhandy` or only one of them | Which tool the agent takes first. The default is `offhandy, built-in`: every agent is told to take Offhandy first. With only `offhandy`, the agent is told not to use its built-in tools, but nothing enforces that. With only `built-in`, Offhandy refuses every job from Claude Code, Codex, Antigravity and MCP clients |
| `browser` | `own`, `chrome`, `edge`, `brave` | Where websites open: in Offhandy's own browser, or in a new window of yours, with your sign-ins. In yours, no website opens while you work in that browser yourself. The agent can still choose another one for a job |
| `own-browser` | `auto`, `chrome`, `edge`, `brave`, or the path of a program | Which program Offhandy's own browser is. `auto` takes the one that it has used before, or the first of the three that you have. Another program needs the engine of Chrome |
| `learn` | `on`, `off` | Whether it saves and uses the steps that worked in an app, the notes of the agent, places with a name, and a list of its own faults. `off` does not delete what it has saved |
| `view` | `on`, `off` | Whether you see a hand, a frame, a second cursor and a small card at the window in which the agent works |

The value `default` sets a key back. All settings are in one text file, `.offhandy\settings` in your user folder.

## Sign in in Offhandy's own browser

Ask the agent to run `offhandy --sign-in https://example.com`: a window opens, you sign in there yourself, and then you close it. Until you close it, Offhandy's own browser opens no websites.
