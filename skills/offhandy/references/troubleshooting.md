# Troubleshooting

## Contents
- Quoting in Bash and PowerShell
- What the output says
- Slow or wrong results
- The program itself

## Quoting in Bash and PowerShell

The tool `offhandy` needs none of this: each entry of `args` arrives as it is. For the command, prefer Bash. It gets exactly what the shell passes on, so a wrong quote types a wrong text.

| Value | Git Bash | Windows PowerShell 5.1 |
|---|---|---|
| a number of the list | `@12` | `'@12'`. Without quotes PowerShell drops it silently |
| starts with a slash, like `/home` | put `MSYS_NO_PATHCONV=1` before `offhandy`. Otherwise Git Bash turns it into `C:/Program Files/Git/home` | as it is |
| a Windows path | single quotes: `'C:\reports\a.pdf'` | single quotes |
| double quotes inside | `'say "hi"'` | they get lost: use Bash |
| line breaks | `$'one\ntwo'` | ``"one`ntwo"`` |
| `$`, backticks, `!` | single quotes | single quotes |
| empty, to clear a field | `""` | it gets lost: use Bash |

After `--set`, the output shows the value that the field has now. Compare it with what you wanted.

## What the output says

**`REFUSED`** is a rule of Offhandy, not a fault. Do not look for a way around it.
- a password field, or with `hands` a sign-in page: the user fills it in.
- a link that opens another program: give the user the address.
- a window that is for the user only, such as a terminal, a password manager or a security question of Windows: ask the user, or use your own tools for commands and files.

**`the page has closed`**: start again with `--open`. Say `--done` only at the end of a job.

**`the page shows a dialog`**: read its text in the output, then `--click OK` or `--click Cancel`.

**`the user is typing in this program`**: the step has waited 10 seconds for a pause. Other work first, one more try later.

**`the user is working in this program`**: another window of it is in front, and Windows would send their next letters to the wrong one. Other work first, one more try later. In `edge`, `chrome` and `brave` the user can end this for good with remote debugging: the output says how, and [websites.md](websites.md) has the rest.

**`another session works in this app`**: only one session at a time acts in an app. Try once more later.

**`nothing on the page changed after this step`**: the click reached the page, but the page did nothing visible. Do not click again. `--read` or `--look` shows why, for example a message further up or a field that is still missing. In an app, the click may also have closed the window, as "Don't save" does. So run `offhandy` alone first: it shows which windows are still open. Do not use the title of a closed window again, because it can find another window of the same program.

**`the page has replaced it, so this is not checked`**: read the value with `--list NAME` before you go on.

**`seen` with the wrong text**: a wait ends at the first text that it finds. Choose words that stand on the page only after the step.

**`look before you repeat it`**: the step may have worked. A second click could buy or send twice.

## Slow or wrong results

- A wait that runs to its end: the bad outcome was missing in it. `--read` shows what the page says.
- The list is long: `--list WORD`, which in an app also finds rows that are not on the screen. The list has no such control: it may be in a closed tab, so open that first, or in a closed menu. `--click "File"` shows what is in that.
- A site shows another page than for the user: Offhandy's own Chrome is a profile of its own, without their sign-ins, cookies and extensions. Use `edge` or `chrome`.
- A step was slow (more than 3 s after it found its control): Offhandy writes that down by itself in its list of faults. `offhandy --faults` prints the open ones.

## The program itself

`offhandy doctor` (with the tool: `["doctor"]`) checks the engine, Chrome and the folder of Offhandy, and says after `PROBLEM` what to do. It also says whether the user has allowed `hands`, and whether remote debugging is on in their browsers. It changes no setting.

- **`offhandy` is not found**: with the plugin, `/reload-plugins` or a new session. With the script, a new terminal, or call `~/.offhandy/bin/offhandy.exe`. Only in Claude Code does the plugin give the command to your shell. In Codex and Antigravity, take the path in the first line that the tool prints for `["doctor"]`. A terminal of the user never knows the command of a plugin: run it for them.
- **No browser for Offhandy's own window**: it needs Chrome, Edge or Brave, or the program that `offhandy config own-browser` names. `doctor` says which one it takes. Desktop apps work without one.
- **Another Chrome uses the profile**: a window of `--sign-in` is still open, another copy of Offhandy has a page open, or an older engine is ending. Wait a minute, try once more, then ask the user to close that window.
- **The engine did not start**: an antivirus program may hold the file. Ask the user to look there. Never switch protection off.
- **There is no tool `offhandy`, although the plugin is there**: use the command. The tool comes with a new session.

Offhandy keeps an engine in memory for 10 minutes after the last work, and longer while a page waits to close, so the first call of a job is the slowest one.
