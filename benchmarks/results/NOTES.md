# Smaller tests

These tests do not belong to the big tables in [the benchmark](../README.md): they ran at another time, on another PC or with fewer runs. So do not compare their numbers with those. Some name `web-files`, `web-late` and `web-facts`: these three are no longer in the list of tasks, so you cannot repeat them.

## Claude's built-in browser

The browser of the Claude app runs only there, and not in the test machine. So it got a test of its own on 27 December 2026: the 8 website tasks, once each, on a normal PC with Windows 11. The agents ran in the Claude app, with Claude Sonnet 5.6 at medium effort. Both tools worked at the same time, each with its own copy of the site. Offhandy ran in a version from that day, older than the one in the big tables. Each agent reads the instructions of the whole app first, so all times are longer than those of the big tables. In a first trial earlier that day, with an even older version, both tools did 7 of the 8 tasks, with a median time of 35 s.

| Task | Offhandy | Built-in browser |
| --- | --- | --- |
| `web-board` | 28 s, 6 calls | 35 s, 10 calls |
| `web-facts` | 40 s, 8 calls | 42 s, 8 calls |
| `web-files` | 26 s, 5 calls | needed the user, 302 s |
| `web-form` | 19 s, 4 calls | 28 s, 5 calls |
| `web-frames` | 26 s, 6 calls | 60 s, 8 calls |
| `web-late` | 52 s, 9 calls | 65 s, 7 calls |
| `web-message` | 33 s, 5 calls | 43 s, 7 calls |
| `web-table` | 30 s, 7 calls | 107 s, 21 calls |

Offhandy did 8 of 8, typically in 29 s. The built-in browser did 7 of 8, typically in 43 s. It cannot finish `web-files` without the user: the download opens a window for saving the file. That window was closed by hand without saving the file, because it was not clear that it belonged to the test. The upload in this task also came through only after 4 minutes. The script counted this run as done at first, because it found the same receipt from the run of Offhandy. We corrected that by hand.

One run for each task shows no small differences, and Offhandy was improved with these tasks. The rows are in [`results/builtin-browser.jsonl`](builtin-browser.jsonl).

## Claude's built-in computer use

On 28 December 2026, five jobs in apps, once with each tool, on a normal PC with Windows 11. The agents ran in the Claude app, with Claude Sonnet 5.6. A person had approved the programs before. Offhandy ran as a command with its skill, and with no notes about the program.

Claude's tool can work in the background, or take the whole screen with the mouse and the keyboard. The job said that the user goes on working, so the agent had to stay in the background and could not ask for the screen. With the whole screen it can probably do more of these jobs. We did not test that.

| Job | Offhandy | Claude's computer use, in the background |
| --- | --- | --- |
| Calculator: work out a sum | 15 s, 4 calls, $0.12 | 20 s, 7 calls, $0.23 |
| `app-classic` | 18 s, 8 calls, $0.16 | not done, 46 s, 21 calls, $0.37 |
| `app-modern` | 20 s, 6 calls, $0.15 | not done, 76 s, 34 calls, $0.49 |
| Audacity: read the default sample rate in the settings | 39 s, 14 calls, $0.22 | not done, 63 s, 33 calls, $0.43 |
| A large app that draws itself: open one of its panels | 43 s, 9 calls, $0.25 | not done, 39 s, 17 calls, $0.32 |

Offhandy did 5 of 5, and Claude's tool 1 of 5. In the background, Claude's tool refused the clicks on a dropdown, on a tab, and on the dialogs that Audacity and the last app in the table show at the start. In `app-classic` and `app-modern` it did all but one part.

A script checked `app-classic` and `app-modern`. We checked the other three by hand. An earlier round, while tests kept the PC busy, had the same results in the jobs that both rounds have, but took Offhandy up to 175 s for a job. After that round we repaired two faults that it had shown, in Audacity and in opening programs. A sixth job, in another app, ran only with Claude's tool, which did not finish it, so it does not count here. Five jobs, once each, show no small differences, and we chose the jobs. The rows are in [`results/builtin-computer.jsonl`](builtin-computer.jsonl).

In a trial on 27 December, with an early version of Offhandy and 6 other jobs, Claude's tool did 3 (median 75 s) and Offhandy 4 (106 s).

## Notes of earlier sessions

On 28 December 2026, an agent did a job, and the next session got what it had saved with `--note`. That session did the same kind of job with other data. Beside it, another session did the job without notes. The agents ran in Claude Code with the tool and its skill, on a normal, busy PC with Windows 11: the calls are exact, the seconds are rough. All jobs were done, with and without notes.

Claude Sonnet 5.6, the mean of three pairs (`web-board`: one pair):

| Job | Calls without a note | Calls with it | Time without | Time with it |
| --- | --- | --- | --- | --- |
| `app-classic` | 7.7 | 4.0 | 37 s | 27 s |
| `app-modern` | 4.7 | 2.0 | 55 s | 32 s |
| `web-frames` | 5.3 | 5.0 | 18 s | 25 s |
| `web-board` | 3.0 | 3.0 | 15 s | 15 s |

In the two app jobs, a note saved about half of the calls. On the two websites it saved nothing, and one of them took longer. Haiku 5.5 (4 first jobs) and Opus 5.6 (3 first jobs) saved no note, so there is nothing to compare. Three pairs for a job are few. The rows are in [`results/notes.jsonl`](notes.jsonl).

Since 29 December 2026, Offhandy also keeps the steps that worked in an app by itself. We tried that with one job, `app-classic`. Each model did it three times without notes, and three times with the steps that Offhandy had kept from an earlier job of the same model:

| Model | Calls without | First wording | Second wording | Wording of today |
| --- | --- | --- | --- | --- |
| Haiku 5.5 | 9, 11, 9 | 12, 13, 13 | 10, 9, 10 | 11, 10, 12 |
| Sonnet 5.6 | 8, 6, 8 | 6, 5, 6 | 6, 6, 6 | 5, 6, 6 |
| Opus 5.6 | 7, 6, 6 | 5, 5, 5 | 5, 5, 5 | 5, 3, 3 |

The three wordings are what Offhandy writes around the steps. All jobs were done. Sonnet and Opus needed one to three calls fewer, and Haiku up to three more. The runs with the wording of today came an hour later, with a slightly newer version of Offhandy. One job and three runs are few.

## Other agents and models

On 28 December 2026, [`agents.py`](../agents.py) gave the same 11 jobs to eight models of three agents, once each, on a normal PC with Windows 11. The jobs: `web-form`, `web-late`, `web-files`, `web-message`, `web-table`, `web-board`, `web-frames`, `web-facts`, `app-classic`, `app-modern` and `app-canvas`. The model had only the tool of Offhandy, its skill and the right to read files. The job did not name Offhandy. A script checked the result. We did not publish the rows of these runs, so you cannot check them.

| Agent | Model | Jobs done | Calls | Failed calls | Version of Offhandy |
| --- | --- | --- | --- | --- | --- |
| Claude Code | Haiku 5.5 | 11 of 11 | 76 | 11 | `c1d877e` |
| Claude Code | Sonnet 5.6 | 11 of 11 | 52 | 0 | `c1d877e` |
| Claude Code | Opus 5.6 | 11 of 11 | 46 | 0 | `c1d877e` |
| Codex | gpt-6-luna | 10 of 11 | 62 | 3 | an older one, not noted exactly |
| Codex | gpt-5.6-terra | 11 of 11 | 57 | 8 | an older one, not noted exactly |
| Antigravity | Gemini 4 Hydrogen (medium) | 11 of 11 | 49 | 1 | `a317d31` |
| Antigravity | Gemini 4 Neon (high) | 11 of 11 | 63 | 11 | `a317d31` |
| Antigravity | Gemini Helium (high) | 11 of 11 | 57 | 0 | `a317d31` |

The versions are commits from before the first release. They are not in this repository.

Each row is the last full round of that model. There were earlier rounds, and we changed Offhandy between them. In one of them, Gemini 4 Hydrogen failed at `app-canvas`. The row of each Codex model is put together from two parts, six jobs and five jobs. A later round with Codex stopped after 6 of 11 jobs, all done, because it reached a usage limit.

A failed call is a call in which one step did not work. All 11 failed calls of Gemini 4 Neon belong to `web-table`, where the page stayed empty. In the job that failed, gpt-6-luna ordered the wrong article in `web-facts`: it did not open the product page that named the right one.

Later, the three Gemini models did four jobs once each with a newer version, `ab6768c`: `web-table`, `web-documents`, `app-classic` and `app-canvas`. Claude and Codex did not run with that version.

| Agent | Model | Jobs done | Calls | Failed calls |
| --- | --- | --- | --- | --- |
| Antigravity | Gemini 4 Hydrogen (medium) | 4 of 4 | 25 | 2 |
| Antigravity | Gemini 4 Neon (high) | 4 of 4 | 23 | 2 |
| Antigravity | Gemini Helium (high) | 4 of 4 | 24 | 1 |

These tables do not compare the agents. The versions, the values in the jobs and the load on the PC were different, so we give no times. Do not add the two tables together. One run of a job also says little about a rare fault. Not tried: larger models of Codex, other levels of effort of the Gemini models, and the windows of the Codex and Antigravity apps. All runs used the command lines of the agents.
