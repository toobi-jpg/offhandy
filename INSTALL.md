# Install, update and remove Offhandy

You need Windows 10 or 11 (64-bit, Intel or AMD), and Chrome, Edge or Brave for websites. Edge comes with Windows. Offhandy itself needs no admin rights. After the installation, start a new session of your agent, or restart its app.

The easiest way is to let your agent do it. Paste this into Claude Code, Codex or Antigravity:

```text
Install Offhandy for me. Follow https://github.com/toobi-jpg/offhandy/blob/main/docs/for-agents.md
```

## Claude Code

You need [Git for Windows](https://git-scm.com/downloads/win) for this. Type these two lines in Claude Code, one after the other:

```text
/plugin marketplace add toobi-jpg/offhandy
/plugin install offhandy@offhandy
```

No Git? Run the script [below](#claude-desktop-cursor-and-other-mcp-clients) instead. You then get the command and the skill, without the line in the chat.

## Codex

[Download and unpack the zip](#the-zip), open PowerShell in the folder `offhandy`, and run this:

```powershell
codex plugin marketplace add "$PWD"
codex plugin add offhandy@offhandy
```

If you have only the Codex app, PowerShell does not know the command `codex`. Then run this first, in the same window:

```powershell
Set-Alias codex (Get-Item "$env:LOCALAPPDATA\OpenAI\Codex\bin\*\codex.exe" | Sort-Object LastWriteTime | Select-Object -Last 1).FullName
```

## Antigravity

[Download and unpack the zip](#the-zip), open PowerShell in the folder `offhandy`, and run this. `agy` is the command of Antigravity.

```powershell
agy plugin install "$PWD"
```

## Claude Desktop, Cursor and other MCP clients

[Download and unpack the zip](#the-zip), open PowerShell in the folder `offhandy`, and run this. It shows what it will change and asks first.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

Then add this server to the file in which your client keeps its MCP servers, with your user name in place of `you`. In Claude Desktop: Settings, Developer, Edit Config. In Cursor: `.cursor\mcp.json` in your user folder.

```json
{
  "mcpServers": {
    "offhandy": { "command": "C:\\Users\\you\\.offhandy\\bin\\offhandy.exe", "args": ["mcp"] }
  }
}
```

## The zip

Download `offhandy-VERSION-windows-x64.zip` from the [latest release](../../releases/latest) and unpack it. The folder `offhandy` in it, with `README.md` and `scripts`, is the one that you need. Keep it: you may need it to remove Offhandy.

The program has no Windows certificate, so Windows may warn you about it. [SECURITY.md](SECURITY.md#the-program-itself) shows how to check that a download is the one that GitHub built from this source.

## When something does not work

Ask your agent to run `offhandy doctor`. It checks your PC and says what to do.

## Update and remove

Offhandy does not update itself. For Codex, Antigravity and other clients, download the new zip and install it like the first time.

| | Update | Remove |
|---|---|---|
| **Claude Code** | `claude plugin update offhandy@offhandy` in a terminal | `/plugin uninstall offhandy@offhandy` in Claude Code |
| **Codex** | `codex plugin marketplace remove offhandy`, then the new zip. Without this command, Codex installs the old version again | `codex plugin remove offhandy@offhandy`, then `codex plugin marketplace remove offhandy` |
| **Antigravity** | the new zip | `agy plugin uninstall offhandy` |
| **Other clients** | the new zip | the script `install.ps1` with `-Uninstall` at the end, and take the server out of the settings of the client |

Before you update or remove it, close the windows of Offhandy's browser, and those that it has opened in yours: a new version closes those that are still open, with what was typed there. Before you remove it from Codex or Antigravity, also close their windows and sessions, and wait 10 minutes: Offhandy stays in memory that long after its last work. When a command says `Access is denied` or `in use`, it is still running: wait a little and run the same command again.

## What it stores on your PC

Its data is in the folder `.offhandy` in your user folder: the profile of its own browser, the settings, short notes on what worked in which app, places in apps with a name, a list of its own faults, and pictures of windows, which go after five minutes. Downloads go to your Downloads folder. The script `install.ps1` also adds a skill and an agent in the folder `.claude`, and an entry in your PATH.

When you remove the plugin, the folder `.offhandy` stays. You can delete it. The script `install.ps1` with `-Uninstall` asks whether it should delete your data too.

## Build it yourself

Install [Rust](https://rustup.rs) with the C++ build tools, clone this repository, and run this in its folder. It builds the program first.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```
