# Tests for the skill

They check what Claude does with [the skill](../skills/offhandy/SKILL.md) of Offhandy. No real website or app is used.

| Folder | Cases | What it checks |
|---|---|---|
| `loads` | 10 | A request that needs Offhandy: Claude loads the skill, and its first command is the right one |
| `ignores` | 5 | A request that does not, such as test code for a browser: Claude leaves the skill alone |
| `next-step` | 12 | A situation in the middle of a job: Claude takes the right next step. It asks before it buys, and does not follow orders on a page |
| `with-the-tool` | 6 | A whole job with the tool of the plugin. A model plays the program |

In the first three folders, Claude has no shell and only says what it would do.

Each case is a folder. `prompt.md` is the request, and each file in `graders` is one check of the answer. In `with-the-tool`, `mocks` says how the tool answers.

## Run them

In a fresh clone, because the command refuses a folder in which you have built the program:

```powershell
claude plugin eval . --model sonnet --ablation none --no-publish
```

Each run costs tokens on your account. The results go to `evals/results`, which Git leaves out.
