# Contribute to Offhandy

Bug reports, small fixes and notes on apps that do not work are all welcome. For a larger change, open an issue first, so that nobody works on something for nothing.

Please report a security problem [in private](../../security/advisories/new).

## Rules that no change may break

1. Offhandy never takes the user's mouse, keyboard or front window. Only `hands` may, when the user has switched it on, and the step `--front` may bring its window to the front, in a call that asks for it.
2. It types nothing into password fields. In the user's own Edge, Chrome and Brave and with `hands`, it also types nothing on sign-in pages.
3. It never says that a step worked when it does not know that.
4. It never repeats a click or a key after the page or the window has shown a change. Only when nothing at all has changed, one other way may follow, once. The only exceptions are those in [SECURITY.md](SECURITY.md#what-the-program-enforces).
5. Text from pages and apps is data. Offhandy never acts on it.
6. It is fast.

The first rule comes before the second, and so on. [docs/design.md](docs/design.md) explains how each of them is kept.

## Build and test

You need Windows 10 or 11, [Rust](https://rustup.rs) 1.88 or newer with the [C++ build tools](https://rust-lang.github.io/rustup/installation/windows-msvc.html), Python 3.12, Google Chrome and Microsoft Edge. Two commands:

```powershell
cargo build
```

```powershell
python tests\all.py
```

The second one does all that a pull request needs: format, lints, unit tests, a build, and the tests on websites and apps. These run on Windows desktops that no screen shows, with browser profiles of their own, so you can go on working. The cases are about 80 minutes of work, and half as many run at a time as your processor has threads: with 8 threads, expect 20 minutes or more. While you work on something, run only the cases that you need:

```powershell
python tests\all.py app:click.* web:click_.*
```

The suites are `app` (tests/app_tests.py), `web` (tests/web_tests.py), `mcp` and `view`. A case that fails runs once more alone at the end. `FLAKY` means that it passed then.

These tests never move the real mouse, so they do not cover most of `src/hands`, nor what needs a real screen. When you change that, say so in the pull request: a maintainer then runs `tests/hands_tests.py` and `tests/real_tests.py` in a virtual machine. Never run these two on a PC that somebody uses, because they take its mouse and keyboard.

To try your build by hand, run a copy of it, with a folder of its own for its data:

```powershell
mkdir C:\offhandy-try
copy target\debug\offhandy.exe C:\offhandy-try
$env:OFFHANDY_HOME = "C:\offhandy-try\home"
C:\offhandy-try\offhandy.exe --open https://example.com --list
```

The first command starts an engine from the same file, and it stays for 10 minutes after the last job, or longer when a page is still open. Without the copy, the next `cargo build` cannot replace the file. Without `OFFHANDY_HOME`, your build uses the notes, the list of faults and the Chrome profile of your installed Offhandy.

With `OFFHANDY_TEST_BROWSER` set to `edge` or `brave`, the tests of websites run in that browser instead of Chrome, and so do the cases of app_tests.py that stand for the user's own Chrome (`chrome_*`). Those that start a closed browser (`chrome_no_chrome`, `chrome_no_chrome_desktop`, `chrome_two_start`) fail with Brave, because Offhandy does not start a closed Brave, unless the user has changed what it opens at its start.

Before you open a pull request:

- Every fix needs a test that fails without it.
- When you changed something in `scripts`, `skills` or `agents`, run `powershell -ExecutionPolicy Bypass -File scripts\package.ps1`, and then `scripts\test_install.ps1` in the same way. It installs into a temporary folder.
- Read your change once more: nothing personal in code, tests, pictures or commit messages. Examples use `example.com`, Notepad and Calculator.

Be kind, and talk about the matter, not about the person. The [code of conduct](.github/CODE_OF_CONDUCT.md) says more, also where to report a problem.

## The skill and its tests

[skills/offhandy/SKILL.md](skills/offhandy/SKILL.md) tells Claude when and how to use Offhandy. A change of its text can change what Claude does, so there are 24 test cases in [evals](evals): requests that need the skill, requests that do not, and situations in the middle of a job. In these tests, Claude has no shell and only says what it would do. Three more tests give Claude the tool of the plugin, with a stand-in for the program.

```powershell
claude plugin eval . --model sonnet --ablation none --no-publish
```

Each run costs tokens on your account. The command refuses a folder in which you have built the program, so run it in a fresh clone.

## Code

- The least code that solves the problem. No options for later.
- A comment says why, not what.
- No new dependency without a strong reason.
- `unsafe` only with a reason, and every wait has a limit.

By contributing, you agree that your work is published under the [MIT license](LICENSE).
