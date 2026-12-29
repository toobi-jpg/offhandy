# Tests

`all.py` runs the suites on Windows desktops that no screen shows, several cases at a time. You can go on working meanwhile. You need Python 3.12, Google Chrome and Microsoft Edge.

```powershell
python tests\all.py                                        # links, format, lints, unit tests, a build, all suites
python tests\all.py app web:click_.*                       # a build, one whole suite, and some cases of another
python tests\all.py target\debug\offhandy.exe app:own_rows_moved   # one case, with a program that is built already
python tests\web_tests.py --cases                          # the names of the cases. app_tests.py and mcp_tests.py have this too
```

The program has to be one of `cargo build`: that of `scripts\build.ps1` takes no orders from the tests. The unit tests are in the files of `src`.

| Suite | File | What it tests |
|---|---|---|
| `web` | `web_tests.py` | Websites in Offhandy's own browser, and the notes and the list of faults |
| `app` | `app_tests.py` | Windows of apps, the user's own browsers with test profiles, and that nothing takes the front window |
| `mcp` | `mcp_tests.py` | The MCP server |
| `view` | `view_move.py`, `view_check.py`, `view_cover.py`, `view_log.py` | The live view. These have no single cases: `view:view_move` runs one file |

`hidden.py` makes the desktop, `view_common.py` and `view_engine.py` hold what the tests of the live view share.

`chat/` tests the steps in the chat of Claude Code: `claude plugin test .`

## Never on a PC in use

`hands_tests.py` and `real_tests.py` take the real mouse, the keyboard and the front window for minutes. `all.py` leaves them out. Run them only in a virtual machine that nobody uses: `python tests\hands_tests.py --real OFFHANDY.EXE`.

## Pages and windows

- `web/`: the pages of the tests. Most say in a comment at their top what they are for.
- `app_page.html`: a page that only the suite `app` needs.
- `app_window.py`: windows with the classic controls of Windows, and with texts that a program draws itself.
- `app_forms.ps1`, `app_net.cs`: Windows Forms and WPF. `app_qt.ps1`: a window that looks like one of Qt.
- `app_opens.cs`: a program that opens documents, for `--start` with a path.
- `hands_window.cs`: the windows for `hands_tests.py`.
