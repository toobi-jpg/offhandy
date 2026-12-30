# Settings

Tell your agent what you want, such as "Offhandy should use my Edge". Or do it yourself in a terminal: `offhandy config` lists the settings, and `offhandy config KEY VALUE` sets one.

With a plugin, your terminal does not know the command `offhandy`, so ask the agent. It needs a shell for this, because the MCP tool changes no setting but `where`.

| Key | Values | What it decides |
|---|---|---|
| `order` | `offhandy, built-in` or `built-in, offhandy` or only one of them | Which tool the agent takes first. The default is `offhandy, built-in`: every agent is told to take Offhandy first. With only `offhandy`, the agent is told not to use its built-in tools, but nothing enforces that. With only `built-in`, Offhandy refuses every job from Claude Code, Codex, Antigravity and MCP clients |
| `where` | `auto`, `background`, `front` | Where the windows of a job stand. The agent asks you once, before its first job. `auto`: a minimized app stays minimized, and other windows go to the side screen, where you can watch. `background`: nothing on your screens moves, and web pages open behind your windows. `front`: the window comes up where you see it, also from minimized. With one screen, your windows make room for it. Your keyboard stays yours in all three. What you say in a request counts for that job, such as "in the background" |
| `browser` | `own`, `chrome`, `edge`, `brave` | Where websites open: in Offhandy's own browser, or in a new window of yours, with your sign-ins. In yours, no website opens while you work in that browser yourself, unless you have switched on [remote debugging](../SECURITY.md#your-own-edge-chrome-and-brave) there. The agent can still choose another one for a job |
| `own-browser` | `auto`, `chrome`, `edge`, `brave`, or the path of a program | Which program Offhandy's own browser is. `auto` takes the one that it has used before, or the first of the three that you have. Another program needs the engine of Chrome |
| `learn` | `on`, `off` | Whether it saves and uses the steps that worked in an app, the notes of the agent, places with a name, and a list of its own faults. `off` does not delete what it has saved |
| `view` | `on`, `off` | Whether you see a hand, a frame and a second cursor at the window in which the agent works |
| `steps` | `off`, `on` | Whether a small card there also names the steps. `off` is the default |

The value `default` sets a key back. All settings are in one text file, `.offhandy\settings` in your user folder.

## Sign in in Offhandy's own browser

Ask the agent to run `offhandy --sign-in https://example.com`: a window opens, you sign in there yourself, and then you close it. Until you close it, Offhandy's own browser opens no websites.
