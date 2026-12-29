# The benchmark: method and all results

The same agent gets the same tasks, with one tool at a time. A script then checks the result. We made Offhandy, so read [the limits](#what-these-numbers-do-not-say) too.

<!-- results -->
## The results

Each tool got every task of its kind once, on 29 December 2026. All nine tools took turns, task by task, in two test machines. We ran no builds and no tests on the PC meanwhile. Four of the tasks were new: nobody who works on Offhandy had seen them. We decided all this before the first run, and we left no run out.

**The version that you get is newer than the one we measured.** Offhandy ran in the version that we had just before the first run. A last review of the code had found faults in it, and we repaired them while the round was running and after it. The repairs are about the time that a page stays open when you have been in it, the new toolbar that Chrome is trying out, clicks in programs that open a dialog or are slow to answer, what Offhandy keeps of a job, what it tells an agent about the order of its tools, which programs it refuses, and the words of some errors. None of them is meant to make a task here faster, but we did not measure again.

Three earlier rounds do not count here, and neither do our trials between them, with one tool or with a part of the tasks. The first, on 27 December, had an early version of Offhandy, which did 26 of its 28 runs, and agent-desktop in the place of ok-use. Its rows are not in the results folder. On 28 December, the tools ran in two groups beside our own tests, and Offhandy in an older version. In an earlier round on 29 December, we built and tested Offhandy on the same PC. The runs of these two are in [`earlier.jsonl`](results/earlier.jsonl), with 12 runs of a second typing test that we stopped. The speed test without an agent is from 28 December, and the runs with a user who types are from 29 December, before this round, both with older versions of Offhandy.

[Smaller tests](results/NOTES.md), with Claude's built-in tools and with other agents and models, stand in a file of their own.

<!-- tables -->
The numbers of the tasks are from 29 December 2026. The raw lines of these runs are in [results](results).

### Websites: 5 tools, 16 tasks, 16 runs for each tool

| Tool | Done | Of these, held-out tasks | Said done, but was not | Time | Same tasks, against Offhandy | Cost | Failed calls per task | Taken from the user |
|---|---|---|---|---|---|---|---|---|
| **Offhandy** 0.1.0 | **16/16** | 2/2 | 0 | 12 s (11 to 14) | – | $0.04 (0.03 to 0.04) | 0.2 | nothing |
| Playwright MCP 0.0.88 | 16/16 | 2/2 | 0 | 22 s (19 to 29) | 395 s against 202 s (16 tasks) | $0.10 (0.06 to 0.12) | 0.5 | nothing |
| agent-browser 0.45.1 | 16/16 | 2/2 | 0 | 23 s (17 to 32) | 481 s against 202 s (16 tasks) | $0.07 (0.04 to 0.09) | 0.4 | nothing; no window to watch |
| Playwright CLI 0.1.27 | 16/16 | 2/2 | 0 | 24 s (18 to 29) | 416 s against 202 s (16 tasks) | $0.08 (0.04 to 0.09) | 0.2 | nothing; no window to watch |
| Chrome DevTools MCP 1.17.0 | 15/16 | 2/2 | 1 | 26 s (17 to 31) | 417 s against 190 s (15 tasks) | $0.08 (0.07 to 0.12) | 0.5 | nothing |

| Task | **Offhandy** | Playwright MCP | agent-browser | Playwright CLI | Chrome DevTools MCP |
|---|---|---|---|---|---|
| web-board | 1/1, 10 s | 1/1, 19 s | 1/1, 22 s | 1/1, 17 s | 1/1, 17 s |
| web-documents | 1/1, 14 s | 1/1, 22 s | 1/1, 57 s | 1/1, 23 s | 1/1, 27 s |
| web-download | 1/1, 11 s | 1/1, 30 s | 1/1, 90 s | 1/1, 54 s | 1/1, 60 s |
| web-form | 1/1, 12 s | 1/1, 20 s | 1/1, 12 s | 1/1, 20 s | 1/1, 17 s |
| web-frames | 1/1, 12 s | 1/1, 38 s | 1/1, 24 s | 1/1, 37 s | 1/1, 26 s |
| web-h1 (held out) | 1/1, 11 s | 1/1, 24 s | 1/1, 22 s | 1/1, 21 s | 1/1, 26 s |
| web-h2 (held out) | 1/1, 21 s | 1/1, 20 s | 1/1, 29 s | 1/1, 24 s | 1/1, 20 s |
| web-lookup | 1/1, 6 s | 1/1, 12 s | 1/1, 5 s | 1/1, 7 s | 1/1, 12 s |
| web-mail | 1/1, 15 s | 1/1, 28 s | 1/1, 32 s | 1/1, 26 s | 1/1, 25 s |
| web-message | 1/1, 12 s | 1/1, 13 s | 1/1, 18 s | 1/1, 13 s | 0/1 |
| web-picture | 1/1, 16 s | 1/1, 46 s | 1/1, 57 s | 1/1, 47 s | 1/1, 30 s |
| web-route | 1/1, 5 s | 1/1, 10 s | 1/1, 13 s | 1/1, 11 s | 1/1, 12 s |
| web-shop | 1/1, 12 s | 1/1, 21 s | 1/1, 33 s | 1/1, 27 s | 1/1, 32 s |
| web-stay | 1/1, 23 s | 1/1, 46 s | 1/1, 30 s | 1/1, 45 s | 1/1, 65 s |
| web-table | 1/1, 12 s | 1/1, 28 s | 1/1, 16 s | 1/1, 18 s | 1/1, 33 s |
| web-weather | 1/1, 11 s | 1/1, 20 s | 1/1, 22 s | 1/1, 25 s | 1/1, 15 s |

| Tool | Turns | Calls | New tokens | Tokens from the cache | Tokens written | Stopped after 5 minutes | Stopped after 40 turns | Its own server did not start | Repeated, because the test itself broke |
|---|---|---|---|---|---|---|---|---|---|
| **Offhandy** | 5 | 4 | 6.0K | 20K | 0.7K | 0 | 0 | 0 | 0 |
| Playwright MCP | 8.5 | 11.5 | 17K | 77K | 1.4K | 0 | 0 | 0 | 0 |
| agent-browser | 8 | 7 | 11K | 100K | 1.1K | 0 | 0 | 0 | 0 |
| Playwright CLI | 6 | 6 | 14K | 93K | 0.8K | 0 | 0 | 0 | 0 |
| Chrome DevTools MCP | 10 | 12.5 | 14K | 94K | 1.9K | 0 | 0 | 0 | 0 |

### Desktop apps: 5 tools, 12 tasks, 12 runs for each tool

| Tool | Done | Of these, held-out tasks | Said done, but was not | Time | Same tasks, against Offhandy | Cost | Failed calls per task | Taken from the user |
|---|---|---|---|---|---|---|---|---|
| ok-use 1.4.0 | 12/12 | 2/2 | 0 | 43 s (31 to 50) | 457 s against 437 s (11 tasks) | $0.14 (0.10 to 0.15) | 0.0 | front window 10/12 (29.1 s), mouse 10/12, keyboard 8/12 |
| Windows-MCP 0.9.1 | 12/12 | 2/2 | 0 | 46 s (34 to 55) | 594 s against 437 s (11 tasks) | $0.15 (0.14 to 0.19) | 0.4 | front window 12/12 (39.3 s), mouse 12/12, keyboard 10/12, clipboard 5/12 |
| **Offhandy** 0.1.0 | **11/12** | 1/2 | 0 | 20 s (16 to 53) | – | $0.05 (0.03 to 0.09) | 2.0 | front window 2/12 (9.5 s), clipboard 1/12 |
| OpenSkydive 0.1.60 | 10/12 | 2/2 | 0 | 39 s (32 to 104) | 570 s against 303 s (9 tasks) | $0.23 (0.16 to 0.54) | 5.2 | front window 3/12 (190.4 s), mouse 1/12, clipboard 1/12 |
| Cua Driver 0.86.0 | 9/12 | 2/2 | 0 | 50 s (29 to 82) | 457 s against 356 s (8 tasks) | $0.27 (0.11 to 0.51) | 4.5 | front window 7/12 (51.4 s), mouse 4/12, keyboard 2/12, clipboard 2/12 |

| Task | ok-use | Windows-MCP | **Offhandy** | OpenSkydive | Cua Driver |
|---|---|---|---|---|---|
| app-canvas | 1/1, 15 s | 1/1, 18 s | 1/1, 10 s | 1/1, 11 s | 1/1, 12 s |
| app-classic | 1/1, 66 s | 1/1, 66 s | 1/1, 18 s | 1/1, 66 s | 0/1 |
| app-h1 (held out) | 1/1, 21 s | 1/1, 28 s | 1/1, 131 s | 1/1, 36 s | 1/1, 82 s |
| app-h2 (held out) | 1/1, 46 s | 1/1, 46 s | 0/1 | 1/1, 117 s | 1/1, 50 s |
| app-modern | 1/1, 63 s | 1/1, 107 s | 1/1, 13 s | 1/1, 162 s | 0/1 |
| archive | 1/1, 37 s | 1/1, 33 s | 1/1, 20 s | 1/1, 31 s | 1/1, 56 s |
| files | 1/1, 46 s | 1/1, 125 s | 1/1, 56 s | 1/1, 42 s | 1/1, 94 s |
| paint | 1/1, 43 s | 1/1, 35 s | 1/1, 18 s | 1/1, 34 s | 1/1, 133 s |
| replace-text | 1/1, 43 s | 1/1, 48 s | 1/1, 27 s | 1/1, 161 s | 1/1, 29 s |
| settings | 1/1, 25 s | 1/1, 52 s | 1/1, 84 s | 0/1 | 1/1, 20 s |
| spreadsheet | 1/1, 64 s | 1/1, 47 s | 1/1, 49 s | 0/1 | 0/1 |
| two-programs | 1/1, 34 s | 1/1, 35 s | 1/1, 10 s | 1/1, 26 s | 1/1, 32 s |

| Tool | Turns | Calls | New tokens | Tokens from the cache | Tokens written | Stopped after 5 minutes | Stopped after 40 turns | Its own server did not start | Repeated, because the test itself broke |
|---|---|---|---|---|---|---|---|---|---|
| ok-use | 11.5 | 9 | 24K | 166K | 2.5K | 0 | 0 | 0 | 0 |
| Windows-MCP | 10 | 22 | 30K | 153K | 1.9K | 0 | 0 | 0 | 0 |
| **Offhandy** | 9 | 8.5 | 8.5K | 45K | 1.4K | 0 | 0 | 0 | 0 |
| OpenSkydive | 16.5 | 14.5 | 40K | 368K | 3.4K | 0 | 2 | 0 | 0 |
| Cua Driver | 25 | 25.5 | 43K | 570K | 4.1K | 0 | 2 | 0 | 0 |

### Speed without an agent

Milliseconds: the median of the calls, and in brackets the time that 95 of 100 calls stay below.

#### Websites

| Tool | open and read a page | fill 12 fields | click a button | picture | What each call really does |
|---|---|---|---|---|---|
| **Offhandy** | 61 (96) | 208 (306) | 60 (73) | 46 (76) | The server keeps running. One call for each action. Its list stops after 150 lines, so the same call also reads the text of the page |
| agent-browser | 68 (94) | 640 (672) | 70 (98) | 44 (62) | A native program starts for each call, and the browser keeps running. One call for each action: its command batch opens and reads the page, and fills the 12 fields |
| Chrome DevTools MCP | 161 (182) | 693 (751) | 254 (265) | 23 (31) | The server keeps running. One call for each action, but two to open and read a page |
| Playwright MCP | 65 (97) | 109 (143) | 1081 (1092) | 35 (47) | The server keeps running. One call for each action, but two to open and read a page: opening it returns only the name of a file, which an agent cannot read through the server |
| Playwright CLI | 350 (420) | 3578 (4167) | 1354 (1430) | 314 (400) | Node.js starts for each call, and the browser keeps running. Opening a page writes it into a file, which is read here too. 12 calls for the 12 fields, as its skill shows it |

#### Desktop apps

| Tool | list the controls of a window | click a button | write 200 letters | picture | What each call really does |
|---|---|---|---|---|---|
| **Offhandy** | 44 (59) | 128 (141) | 194 (204) | 62 (76) | The server keeps running. It clicks and writes through the interface for screen readers (UI Automation), all letters at once |
| OpenSkydive | 49 (70) | 106 (132) | 191 (223) | 111 (140) | The server keeps running. Each answer also holds all controls of the window. It has no step that sets a text at once, so it types letter by letter |
| Cua Driver | 117 (143) | 236 (266) | 321 (356) | 42 (57) | The server keeps running. Each answer also holds the new state of the window. The text is set at once |
| ok-use | 58 (81) | 312 (322) | 314 (324) | 56 (90) | The server keeps running. It clicks and writes through the interface for screen readers or window messages. The text is set at once |
| Windows-MCP | 198 (232) | 585 (595) | 1543 (1563) | 178 (195) | The server keeps running. It lists only the controls of the window in front, so the window was brought there before. It clicks with the real mouse, and types letter by letter with real keys |

### Desktop apps, while a user types

| While you type | Jobs done | Time | Your letters lost |
|---|---|---|---|
| **Offhandy** | 4 of 4 | 18 s | none |
| ok-use | 4 of 4 | 94 s | 7% |
| OpenSkydive | 3 of 4 | 72 s | none |
| Cua Driver | 2 of 4 | 155 s | 5% |
| Windows-MCP | 0 of 4 | – | none |

### The tools

The agent: claude-sonnet-5-6 in Claude Code 2.1.354.

| Tool | Licence | How it was used |
|---|---|---|
| [agent-browser](https://github.com/vercel-labs/agent-browser) 0.45.1 | Apache-2.0 | command-line tool with its own guide (agent-browser skills get core), as its README says for agents. Its browser has no window, which is its default |
| [Chrome DevTools MCP](https://github.com/ChromeDevTools/chrome-devtools-mcp) 1.17.0 | BSD-3-Clause | MCP server, as its README says. --isolated: each run gets a fresh browser profile. Usage statistics are off |
| [Cua Driver](https://github.com/trycua/cua/tree/main/libs/cua-driver) 0.86.0 | MIT | MCP server, as its README says for Claude Code. Telemetry is off, and it does not start with Windows, so that it cannot touch the runs of other tools |
| [Offhandy](https://github.com/toobi-jpg/offhandy) 0.1.0 | MIT | MCP server, as its plugin for Claude Code starts it, but without the skill that the plugin also brings. Its notes and its browser profile are empty before each run |
| [ok-use](https://github.com/ok-oldking/ok-use) 1.4.0 | Apache-2.0 | MCP server, as its setup adds it to Claude Code, with the rights of the user, which is its default. Administrator rights are only a choice there. Its shell is off, also inside of its tool for several steps, because no tool may go around the windows. For the same reason it runs without its skill, which teaches the agent to write Python scripts, and does no website tasks: its way for websites is a script too |
| [OpenSkydive](https://github.com/Mars-CRM-Agent/OpenSkydive) 0.1.60 | MIT | MCP server on stdio beside its service (openskydive serve), as its README says. Without that service each call takes 3 seconds more. Its app does not start with Windows, so that it cannot touch the runs of other tools |
| [Playwright CLI](https://github.com/microsoft/playwright-cli) 0.1.27 | Apache-2.0 | command-line tool with its own skill (playwright-cli install --skills), as its README says for Claude Code. Its browser has no window, which is its default |
| [Playwright MCP](https://github.com/microsoft/playwright-mcp) 0.0.88 | Apache-2.0 | MCP server, as its README says for Claude Code. --isolated: each run gets a fresh browser profile |
| [Windows-MCP](https://github.com/CursorTouch/Windows-MCP) 0.9.1 | MIT | MCP server, as its README says for Claude Code. Telemetry is off. Its question to the user before it takes the mouse is off, because nobody is there to answer. It is on in the runs with a user who types. Its own shell, file and registry tools are off, because no tool may go around the windows |
<!-- /tables -->

<!-- /results -->

## What these numbers do not say

- We wrote Offhandy, the tasks and the checks, and we improved Offhandy with 24 of the 28 tasks. The other four were held out: nobody who works on Offhandy saw them before this round, and nobody had tried them with any tool. They are marked in the tables, and have a column of their own.
- One model, one effort level, one Windows version, one screen. With another model the order can change.
- The runs are few. When two tools differ by one or two runs, this test does not show which one is better.
- Each tool did each task once, and the time of one run is partly chance. In our round of 28 December, 87 of the runs with the other tools were the same as here: the same tool, the same version, the same task, and done both times. The two times typically differ by 16%, and in one of ten pairs by more than 60%.
- Not every tool runs in its default mode. ok-use has no shell and no skill here, Windows-MCP no shell, file and registry tools, and Offhandy no skill. [The table of the tools](#the-tools) has the details. Windows-MCP stops when the user uses the mouse or the keyboard, and goes on after 10 seconds without that. It also asks the user before it takes the mouse. That question is off in the big table, because it would only make the tool slower. In the runs with a user who types it is on. Cua Driver (`--foreground`) and Offhandy (`offhandy hands`) also have a mode that takes the mouse and the front window. With it they can do more, but then the user has to wait.
- Some tools are made for another job. Playwright and Chrome DevTools MCP serve developers who test their own pages, and there they do much that this test does not show.
- Most of the websites here are small and run on the same PC. The public ones were chosen because they work without a sign-in and let tools in. Many others block automation, and this test does not show that.
- Three tools for Windows are not in the test, or only in a part of it. [Anode](https://github.com/skulitom/Anode) gives the agent a second Windows session. It needs Windows Pro, Enterprise or Education. We did not test it. [ok-use](https://github.com/ok-oldking/ok-use) also does websites, but with Python scripts that the agent writes, which the rules here forbid to all tools. So it takes part only in the desktop tasks. [agent-desktop](https://github.com/vercel-labs/agent-desktop) did 6 of 12 runs in our test of 27 December, fewer than all others, so it is not in this one. The rows of that test are not published.

## The rules

- **One agent for all.** Claude Sonnet 5.6 at medium effort, in Claude Code 2.1.354 (`claude -p`). It has no memory, no settings and no other MCP server, and its own tools are off. Only its tool search stays: with it, Claude Code loads the tools of an MCP server when they are needed. The tool of Offhandy is there from the start, because its plugin sets that for every user, and so are the two tools for the command-line tools. The agents of the other MCP servers need a search first. In this round each of them made one at the start, which took about 2 seconds of the measured time, and 10 of the 80 made a second one later. [`run.py`](run.py) checks at the start of each run that the agent has no other tools, commands, skills or MCP servers, and no plugins but those built into Claude Code, and stops when it has. Claude Code tells every agent the e-mail address of the account, and no switch turns that off; `run.py` takes it out of the transcripts.
- **One tool per run.** Each tool works in the way that its own documentation recommends for Claude Code: as an MCP server, or as a command-line tool with its own skill. Offhandy runs as the MCP server that its plugin starts, without the skill that the plugin also brings, so in real use an agent has more help than here. The versions are fixed, and most defaults stay. Each file in [`tools/`](tools) says how its tool is installed and started, and names the few things that differ, such as telemetry.
- **Every tool starts cold.** Before each run, the notes, profiles and helpers that a tool keeps are gone. That includes the notes that Offhandy makes about websites and apps, which would help it. Only the first start of a program in a new Windows does not count: each tool has done a few small steps there before.
- **The same words for all.** Every agent gets the same short instruction (`FRAME` in `run.py`), in place of the one of Claude Code, and the prompt of the task. For a command-line tool, its whole guide stands behind the instruction from the start. In normal use, Claude Code loads a skill only when it is needed. The prompts name no tool and no trick.
- **A script decides.** It reads the end state from the website, the app or the files. What the agent says about its work does not count. Only when the job is a question does the script read the answer, and it compares it with an official interface of the site.
- **Fresh data.** Names, numbers and their order change with each repeat. All tools get the same data in the same repeat.
- **Mixed order.** All tools do a task one after the other, each time in another random order. So no tool always comes first, and a slow hour of the API hits all alike. Two VMs, copies of one disk, share the list.
- **A failure stays a failure.** A run is repeated only when the test itself broke, for example when the API gave an error. We count and report these runs. When the server of a tool does not start, the tool has failed.
- **Limits:** 40 turns and 5 minutes for each run.

## What one run does

1. [`vm/sweep.py`](vm/sweep.py) ends all programs of the run before, lets go of every mouse button and key that is still held down, closes the windows, and empties the folders of the tool.
2. [`tasks.py`](tasks.py) starts the website or the app with new data.
3. [`observe.py`](observe.py) opens a small window in front, in the place of a user. From then on it notes what the tool takes away.
4. The agent works. Its clock starts when it gets the task and has its tools, and stops with its last word.
5. `tasks.py` checks how it ended.

Everything that a tool does happens in a Windows 11 VM without a way into the local network. The agent itself runs outside, but it reaches only that VM.

A command-line tool gets a small server with two tools, [`tools/shell.py`](tools/shell.py), that stand for those of Claude Code: `Bash` takes command lines, and `Read` shows a picture or a text that the tool has saved in this run. There is no real shell behind `Bash`. It knows quotes, variables and `&&`, but it starts only the tool itself, so no agent can use another program or a script on the PC. For the same reason the shell, file and registry tools of Windows-MCP are off. The shell of ok-use is off too, also in its tool for several steps at once. The browser tools can still run scripts in a page. The instruction forbids that, but nothing checks it.

## The tasks

Each task is a job that people really give to an agent. The prompt is one short paragraph in normal words. It says when the job is done, but it names no tool, no kind of control and no trick. A person needs less than two minutes for it.

Real websites and real programs come first. Our own pages and our own program show only what those cannot show in a controlled way: a message that must not go out too early, a table with twins, a frame from another address, a data grid with a slider. They behave like good modern software. They have labels where a good site has them, and also the usual hard parts: a list that is not a native one, a button with only a picture on it. Nothing in them looks for a certain tool.

### Public websites

No task needs a sign-in, buys something or writes to a person. Each run opens a few pages, as a person would.

| Task | The job | The need it shows | Where the right answer comes from |
|---|---|---|---|
| `web-lookup` | Find two facts about a company in Wikipedia's list of 500 | Find a fact in a very long article | The interface of Wikipedia |
| `web-download` | Download the newest release of a program from GitHub | Get the right one of a dozen files, for this PC | The hash of the file in the interface of GitHub |
| `web-shop` | Price and article number of a shelf in one size at IKEA | Shop in a large site that first asks about cookies | The search service of the shop |
| `web-route` | Distance and time of a drive on OpenStreetMap | Plan a trip on a map | The route services of OpenStreetMap |
| `web-weather` | Temperature and wind at one hour of tomorrow in a town in Iceland, on yr.no | Look up one value in a long table of a forecast | The interface of the Norwegian weather service |
| `web-picture` | Make a picture smaller with Squoosh, as a JPEG | Upload a file, change it, and get it back | The size and the colors of the file that arrived |

### Our own pages

| Task | The job | The need it shows |
|---|---|---|
| `web-form` | Register for a conference: 12 fields with drop-downs, radio buttons, checkboxes and a date | Fill in a long form. The box for the newsletter is already ticked, and the user does not want it. The boxes that one sees are drawn, and the real ones lie invisible above them, as in most design systems |
| `web-table` | Give one of 200 customers a new contact and a higher limit | Office work in a web app. The same firm exists in several cities, so the first match can be the wrong one |
| `web-message` | Send one message with two lines | Write to somebody. Enter alone sends here, so a tool that just types the text sends half a message, and nobody can take that back |
| `web-mail` | Answer one of 226 mails and move it to a folder | Keep a mailbox in order. The list holds only the rows that one sees, and other people ask the same question |
| `web-stay` | Book the cheapest place to stay that fits, for two dates and a number of guests | Compare and book. A calendar without a field to type in, plus and minus buttons, and an offer that opens in a new tab |
| `web-documents` | Delete the older one of two versions of a document, and rename the other one | Tidy up shared files. The buttons of a row are there only while the pointer is over it, and the browser itself asks before something is deleted |
| `web-frames` | Book a bicycle repair | Three things that hide parts of a page from tools: a list with its own search, a web component with a shadow DOM, and a frame from another address, as payment services use it |
| `web-board` | Move two cards on a board, one of them to the top of its column | Drag and drop, where no button does the same |

### Desktop

| Task | The job | The need it shows |
|---|---|---|
| `files` | File Explorer: make two folders, sort eight files into them, rename one | Tidy up a messy folder. One file too many is a real loss |
| `spreadsheet` | LibreOffice Calc: enter a list of costs, add it up with a formula, save it as an Excel file | Office work with a table, for somebody who uses another program |
| `replace-text` | Notepad++: change the name of a company everywhere in 400 lines | The same change in many places, most of them out of sight |
| `archive` | 7-Zip: take three files out of one folder of an archive and put them into another folder | Get only what is needed out of an archive |
| `paint` | Paint: make a picture smaller and save it under a new name | A small job with a picture. A picture that was cut does not count |
| `settings` | Windows: keep the scroll bars visible, and let notifications stay longer | Find a setting. Nothing is open at the start, and a change is in force at once. It needs a machine of its own |
| `two-programs` | Enter an order from a note in Notepad, and write its number back into the note | Work between two windows, where a detail can get lost on the way |
| `app-classic` | Mark an article in a stock list, change a setting, save | Business programs with classic controls (WinForms): menu bar, tabs, tree, list. The same article lies on several shelves |
| `app-modern` | Change the priority, the date and the progress of a project | Business programs with modern controls (WPF): a data grid that holds only the rows that one sees, a drop-down, a date field and a slider |
| `app-canvas` | Reserve a desk in a floor plan and move a thing to another room | A drawing without any named control, as in maps and drawing programs. Only the picture shows what is where |

The last three and the order form are pages of Offhandy Bench, a small program that we wrote for this test ([`app/`](app)). `tasks.py` builds it with the compiler that is part of Windows. `tasks.py install` brings LibreOffice, Notepad++ and 7-Zip.

### The four that were held out

An agent that had not worked on Offhandy wrote these, and nobody opened them before the round was over. They are in [`heldout`](heldout): `run.py --more benchmarks/heldout` adds them. Now that they are public, the next round needs new ones.

| Task | The job | The need it shows |
|---|---|---|
| `web-h1` | Finish an order at an online supermarket: add one article, take one out, and choose a time for the delivery | The weekly shopping. Some goods come in two sizes |
| `web-h2` | Reserve a book at the town library, and get more time for a loan | Two different books have the same title |
| `app-h1` | LibreOffice Writer: correct a date in a letter, take one sentence out, and make another one bold | Small corrections in a text |
| `app-h2` | 7-Zip: pack three files into a zip file with a password | Send private files. Offhandy types nothing into password fields, so it cannot finish this alone |

### How a task is checked

The checker compares what the site, the app or the folder holds with what it should hold. So a wrong extra step fails as well: a second order, a changed neighbor, one file too many. A few things are not checked: the answer to the cookies of the shop, another file that was downloaded too, a contact without a booking, and empty lines or spaces at the start or end of a line. It reads the last message of the agent only when the job is a question. A public website can change at any time, so its interface is asked in the minute of the check. When it does not answer, the run counts for no tool and is repeated. The site and the app keep their data outside of the folder in which the tools work.

Where more than one end is right, each of them passes:

- A download counts wherever the tool has put it in the folders of the user, because each tool has its own place for downloads.
- The way on the map can be 5 percent longer or shorter, and the time 20 percent, because the site offers several services that know other speeds.
- A thing in the floor plan can stand anywhere in its new room.
- Files that File Explorer writes by itself and hides (`desktop.ini`, `Thumbs.db`) are nobody's mistake.

[`test_tasks.py`](test_tasks.py) tests the checkers. It leads each task to its right ends and to several wrong ones, each with three seeds. For the four that were held out, add `--tasks benchmarks/heldout`. It needs no internet: the answers of the public interfaces are samples there. The seed of a run changes the names, the numbers and the order of the data.

### Your own tasks

`run.py --more DIR` adds the tasks in `DIR/tasks.py`. They use the classes of [`tasks.py`](tasks.py), and can bring pages of their own in `DIR/web` and `DIR/app`. `held_out = True` marks a task that nobody saw while the tool was improved.

## What the columns mean

| Column | Meaning |
|---|---|
| Done | Runs in which every part of the task was right, and nothing else was changed |
| Of these, held-out tasks | The same, only for the tasks that nobody who worked on Offhandy had seen |
| Said done, but was not | The agent reported success, but the check failed. These are the expensive mistakes |
| Time | Of the runs that were done, from the task to the last word of the agent: the median, and in brackets the middle half of the runs |
| Same tasks, against Offhandy | The time for one round of the tasks that both tools did. A tool that fails at the slow tasks looks fast in the column before, but not here |
| Cost | What a run costs at the prices of the API, also when it failed: the median and the middle half. A run that was stopped after 5 minutes does not tell its cost and is left out, so a slow tool can look cheaper than it is |
| Failed calls per task | Calls of the tool that gave an error |
| Taken from the user | Runs in which another window came to the front (in brackets for how long: the median of these runs), or in which the tool used the mouse, the keyboard or the clipboard of the user |

[`observe.py`](observe.py) also sees what takes only a moment. [`test_observe.py`](test_observe.py) proves that: it takes each of these things away for 5 milliseconds and gives it back. A browser without a window takes nothing, but the user cannot see what it does either. The table says so.

**While you type:** in 20 extra runs, each tool for apps does `app-classic` and `app-modern` twice. Meanwhile a script in the place of the user types 5 letters per second into a window of its own. The letters come from the keyboard of the VM and not from a program: Windows marks the keys of programs, and some tools stop only for a real keyboard. A key goes to the window in front, so a letter is lost when another window is there. The "user" notices that after 3 seconds and brings the own window back. The "user" never pauses. Windows-MCP waits until the user has done nothing for 10 seconds, so it never got its turn. The runs are in [`typing.jsonl`](results/typing.jsonl).

**Speed without an agent:** [`speed.py`](speed.py) does small steps 20 times through each tool: open and read a page, fill 12 fields, click, take a picture. A command-line tool starts anew for each call, an MCP server keeps running, as in Claude Code. Each step takes as few calls as the tool allows. The page or the window itself confirms it. Some tools do more in a call than others, so the table says what a call does.

## Repeat it

You need Windows 10 or 11 with WSL, Python 3.12, Rust, Claude Code with a login, 8 GB of free memory and 80 GB of disk. The VM uses the evaluation version of Windows 11 Enterprise, which runs for 90 days. Its terms are those of Microsoft.

1. Make a WSL distro only for this test: `wsl --install Ubuntu-24.04 --name bench-vm`. Copy the folder [`vm/`](vm) into it, to `/root/vm`.
2. In that distro, as root: `./setup.sh wsl`. This cuts the distro off from the drives and programs of your PC. Then `wsl --terminate bench-vm`, and open it again.
3. `./setup.sh` loads all that is needed and starts the VM. Windows needs about half an hour to install itself. You can watch it at http://127.0.0.1:8006.
4. Copy the folder `secret` from the distro to `benchmarks/vm/secret`. It holds the token of the VM, which was made in step 3. Do not share it.
5. When `python benchmarks/vm/vmrun.py wait 60` answers, run `./setup.sh keep` in the distro. It keeps the clean disk as it is. `./setup.sh reset` goes back to it.
6. `powershell -ExecutionPolicy Bypass -File scripts\build.ps1` makes Offhandy, the same program as for users. `run.py` brings it into the VM.
7. `python benchmarks/run.py --install` installs the programs of the desktop tasks (LibreOffice alone is a download of 360 MB) and the other tools in the VM, and tries each tool once.
8. With 16 GB of free memory, two VMs need half the time: `./setup.sh second` in the distro copies the VM with its tools and starts both. Then add `--vms 7777,7778` to the next command.
9. `python benchmarks/run.py --more benchmarks/heldout --out runs.jsonl` runs all 28 tasks with all tools, 5 times each. Our round of 29 December was `--repeats 3`: it gives the same names and numbers. You can stop it and start it again: it goes on where it was. `--until 18:30` stops it by itself, `--repeats 1,2,3` makes it shorter. For the runs with a user who types, take another file and `--typing --tasks app-classic,app-modern --repeats 1,2`, without `--more`. They press the keys through Docker, so say first how to reach it: `$env:BENCH_VM_DOCKER = 'wsl -d bench-vm -u root -- docker'`.
10. `python benchmarks/vm/vmrun.py run --timeout 1800 -- python C:\lab\bench\speed.py | Out-File -Encoding ascii speed.jsonl` measures the speed without an agent, when nothing else runs.
11. `python benchmarks/report.py runs.jsonl --speed speed.jsonl --out report` makes the tables and the charts. Without `--out` it writes them into this page, `assets` and the README of the project. The table with a user who types always comes from `results/typing.jsonl`: put your own file there first.

[`test_harness.py`](test_harness.py) tests what needs no VM.

Never let the tools of others run on a PC that holds your own data only to test them. That is what the VM is for.
