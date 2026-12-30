# Desktop apps

## Contents
- Find the window
- Steps
- Lists, tables, trees
- While the user is in the same app
- Apps with few controls
- What does not work in the background
- Finishing

## Find the window

```bash
offhandy                             # the open windows
offhandy "Notepad"                   # the controls of that window with their values
offhandy "Notepad" --list save       # only those that contain the word
offhandy --start "Notepad" --list    # starts the app when it is not open yet
offhandy --start ms-settings:colors --set "Choose your mode" Dark --list mode
offhandy --start 'C:\files\one.odt' --front    # opens a file and shows it to the user
```

The WINDOW is a part of the title or the name of the program. The program has the same name in every language: `Calculator` also finds a window called "Rechner". When no window fits, the output lists the open ones. When two fit, use more of the title. A minimized window is fine, but not for `--look` and not for a browser or an Electron app.

`--start` takes the name of the app as the Start menu shows it, or its English name on a Windows in any language: `Calculator` also starts "Rechner". When several apps fit equally well, it starts none and names them; when none fits, it names the closest ones. It also takes an `ms-settings:` address, which opens the right page of the Windows settings at once. It starts no terminal and no program for a console, such as Python. The new window opens behind those of the user and is the window of the next steps in the same call. When the app is open already, `--start` only takes its window. It opens no browser and no link to a website: the output names `edge --open` or `--open` instead. While the user works on the empty desktop, it waits up to 20 s and then fails, because the new window would take their keyboard. Try again later.

`--start` also takes a whole path with a drive letter: a program, a document, a folder, or a link to one. The path stands alone, without arguments.

- A document opens in the program that Windows has for it. When the title of a window of that program names the file, `--start` takes this window and opens nothing. A file of the same name in another folder can have the same title: compare the content when that matters.
- It waits up to 60 s for the window. When no title names the file, the output says so: check with `--list` or `--look` whether the window shows it.
- Refused: scripts and all else that runs commands, a program from the internet that Windows has marked, a link that gives its program arguments, and what is on a server (`\\server\...`). A file that opens in a browser, or for which Windows has no program, is not opened either. The output says what to do: mostly ask the user to open it.
- The file can take the place of the one that the program shows now. While the user types there, `--start` waits, 10 seconds at most, and then fails.

`--front` brings the window in front of the user, also from minimized. Use it only when they want to see the app ("open my project", "show me the layers"), as the last step: from then on they work in that window. It waits up to 10 s until they have not touched the keyboard or the mouse for 1 s. When it fails, because they go on typing or a game or a film fills their screen, tell them that the window is ready.

## Steps

The steps are the same as on a website: `--click`, `--set`, `--type`, `--enter`, `--key`, `--wait`, `--list`, `--read`, `--look`. `--enter` does nothing on a checkbox or a switch and names `--set`. Put a whole dialog into one call:

```bash
offhandy "Contoso Backup" --click "Settings" --set "Keep backups" "30 days" --set "Run at start" on --click "Apply" --wait "Applied|!error" --list keep
```

- Menus: `--click "File > Export"`, or the name of the entry alone. `--click "File"` only shows what is in the menu. Some apps do not say whether they have done an entry. Then the output says that no window has changed since then: check the result before you go on.
- Context menus: `offhandy "Notes" --right "Monday" --click "Rename"`. `--right` alone names the entries, and the menu closes at the end of the run; the next run can still say `--click "Rename"`, and the menu opens again for it. An entry in a menu of the menu: `--click "Send to > Desktop"`. When the window has a button of the same name, a later run takes neither and says how to name each. A right click on a row chooses it. When no menu opens, the step fails: the control has none, or only the real mouse opens it.
- `--double NAME` double-clicks a control, or a place in the last picture. To open an entry of a list, `--key NAME enter` does the same and works in more apps.
- Keys: `--key NAME enter` opens an entry of a list, and `--scroll [NAME] down|up|top|bottom` scrolls. It fails where a wheel would change a slider or a drop-down. `--key page ctrl+s` does the menu entry that has these keys, also when no list has shown it yet. `f1` to `f12` go to the window itself when no menu has them, and the output says whether it looks different then. Other shortcuts that no menu has do not work. In apps that are made with Chromium (Electron), neither shortcuts nor a path such as `"File > Save"` work: click the controls that `--list` shows. `tab` works in pages and in newer apps, not in classic windows: use the name of the next control there.
- A dialog or a message box of the same program belongs to the job. Its controls are in the next list, and its buttons are pressed by name. A second main window, as after `--click "File > New window"`, is in the list only when WINDOW is the name of the program. After a run with a title, `offhandy` alone shows the title of the new window: use that as WINDOW.
- A file dialog of Windows: `offhandy "Save as" --set "File name:" 'C:\reports\week.pdf' --click "Save" --wait "week.pdf"`. When the dialog has closed, `--wait`, `--list`, `--read` and `--look` go on in the window that had opened it. The next click needs the name of that window.
- While a dialog is open that the app waits for, `--look` and the name `page` mean the dialog.
- File Explorer: `--enter "Address Bar" 'C:\reports'` goes to a folder, and `--key "Invoices" enter` opens one that it shows. The address bar takes only the whole path of a folder, because Explorer runs anything else as a command. `--set "week.pdf" "week 52.pdf"` gives a file its new name, without a click on "Rename". The old name must be the whole one, as the list prints it. When the list shows names without their endings, Windows keeps the hidden ending: leave it out of the new name too, as in `--set "week" "week 52"`. It works in the view Details; in the views with icons it is refused. When Explorer asks something about the new name, the output has the question: answer it first.
- `--set` leaves its field afterwards, because many apps use a text only then. When that was not possible, the output says so: read the value back with `--list` after the next step.
- `--type` never presses Enter. Where a line break would be the Enter key, nothing is typed, and the output shows how to go on.
- After a change, read the new value once with `--list WORD`. That is the proof to report. When the title of the window changes, as after saving in many apps, the output names the new one.

## Lists, tables, trees

- A row is one line: `DataItem "Name" | cell | cell`. Any of its cells finds it.
- `--list WORD`, `--click` and `--set` also find rows of a long list that are not on the screen. When two rows fit, the step fails and names both.
- `--set "ROW" on` adds a row to the chosen ones, and `off` takes it out. `--set "BRANCH" open` and `closed` are for a tree.
- `--set "ROW > COLUMN" VALUE` changes one cell.

## While the user is in the same app

The user asks for something in the app that they have in front: do it at once. All steps work there but `--size`, and a moving mouse does not matter.

- While they type or click in it, a step waits until they pause, 10 seconds at most. Then it fails with `the user is typing in this program`. Checkboxes, radio buttons, list entries, tabs, values and reading do not wait.
- When they begin in the middle of a step, it stops and says how far it came. Look before you repeat it.
- When another window of the same app is in front, a click would take their text cursor. So only the steps that do not wait work, until they have left the app or have not touched the PC for 2 minutes (200 seconds for `edge` and `chrome`). The others fail with `the user is working in this program`.

After such an error do other work, and try once more later. Never go around it with `hands`.

## Apps with few controls

Some programs draw everything themselves (games, some launchers and media players), so the list is empty or shows only the window frame.

1. `offhandy "App" --click "View" --click "Large icons" --wait "Ready"`: the texts that you see work as names, also for `--double`, `--right` and `--gone`. Windows reads them from the picture, so they can hold mistakes: `--read` shows them all.
2. When nothing has the name, the output has the picture: `offhandy "App" --click "Layers=640,200"` clicks at that place in it. From then on `--click "Layers"` is enough, also in later sessions, while the window looks the same there. Name only what always stands there, never a row. Without a name, `"640,200"` is a place too.
3. When the app ignores the click, the step says that nothing has changed, or only that the menu has closed and `--look` shows no effect: try the shortcut that the menu shows, such as `--key page f9`. Else ask the user for `hands` (see [hands.md](hands.md)).

A window that the user has minimized stays minimized: buttons, fields and menus work there too, but there is no picture, and some apps show and take less. Only when a step needs more, `--size restore` brings it up behind the other windows, and `--size minimize` puts it away again at the end.

A minimized window of a store app can also show few controls. That is no fault of the app. A minimized window of Chrome, Edge or an app made like a browser (Electron) is refused: it would take the front from the user when it comes up. Ask the user to open it; it can stay behind others.

## What does not work in the background

- `--hover`: the program asks Windows where the mouse is, and that is the user's mouse.
- `--drag` of rows, files, texts and buttons, and in apps made with WPF or Chromium. For files, use Cut and Paste in the menu of `--right`.
- `--right` on a place or on a control without the focus in a WPF app, for the same reason, and `--double` in every WPF app.
- Programs that run as administrator, when Offhandy does not. Windows blocks that on purpose. Do not try to go around it.
- Password fields and the prompts of Windows for admin rights: only the user.
- Terminals, editors with a terminal, password managers, the Start menu, the window in which you run yourself and those of other AI agents (Codex, Antigravity, Cursor, OpenCode): `REFUSED`. Use your own tools for commands and files, or ask the user.
- Games that read the mouse and keyboard directly.

## Finishing

Say `--done` once at the end of the whole job. A window that Offhandy moved goes back to its place, and the app stays open.

`offhandy "Notepad" --close` closes a window, as a click on its X does; `--key page alt+f4` is the same. Close only what you have opened, or what the user wants closed.

- "closed": it is done. Some programs go on without a window, with an icon beside the clock, and the output says so.
- "is still open, because it asks something": the output has the question and its buttons. `offhandy "Notepad" --click "Don't save"` answers it. Not saving loses the changes: ask the user, unless they are your own.
- Several windows fit the name: none closes, and the output names them. Take the whole title.
- A window of the user's own browser closes only when a job has opened it: `offhandy edge --close`.
