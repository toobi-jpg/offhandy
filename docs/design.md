# How Offhandy works

Goal: Claude uses websites and desktop apps while the user types and works in any window, also in their own browser.

## What it is made of
One program, `offhandy.exe`, has three roles. The **client** (`offhandy [WINDOW] [STEPS]`) passes the steps on, prints the answer and ends. The
**engine** (`--engine`) does the steps and stays in memory for 10 minutes after its last work, and longer while a page waits to
close. The **view** (`--view`) draws the hand, the frame, the second cursor and, when the user wants it, the card with the steps. The client starts the engine, and the
engine starts the view, both without a console window.

## The rule above all others
Nothing that Offhandy does may take the keyboard, the mouse, the cursor or the front window from the user, not for one
millisecond and not for one letter. So for websites there is no WM_ACTIVATE, SetForegroundWindow, SendInput,
keybd_event, SwitchToThisWindow or AttachThreadInput at all, and no borrowing of the front. Only `hands` does otherwise, which the user has to
switch on: it has [rules of its own](#the-real-mouse-and-keyboard-hands).

Two exceptions, both through one function in `watch.rs`. The step `--front` brings a window to the front. And the engine gives the front BACK.
[The front window](#the-front-window) has both.

One place where the rule does not hold: when a page of a job opens a small window in the user's own browser over DevTools, the browser itself gives that
window the keyboard, and Offhandy can only give it back. A letter typed in that moment can go there. [Remote debugging](#beside-the-user-remote-debugging) has more.

## Contents
- [Client and engine](#client-and-engine): the pipe between them, who may use it, the MCP server
- [Where its things are](#where-its-things-are): the folder `.offhandy`, and the settings of the tests
- [Websites: Offhandy's own Chrome](#websites-offhandys-own-chrome): how it starts and is driven, downloads, windows, sessions, signing in
- [Steps](#steps): names, clicks, text, waits, and what a step does when a page changes under it
- [Desktop apps](#desktop-apps): UI Automation and messages, when the user works in the same app, lists, pictures, menus, `--drag`, `--size`, `--start`
- [The user's own browsers: `edge` and `chrome`](#the-users-own-browsers-edge-and-chrome): one window for the job, and how it works beside the user when they allow DevTools there
- [The front window](#the-front-window): how the engine gives it back, and `--front`
- [The real mouse and keyboard: `hands`](#the-real-mouse-and-keyboard-hands): the only part that takes the PC
- [The list of faults](#the-list-of-faults): faults, notes and places, and what never gets into them
- [Live view](#live-view): the hand, the frame, the card, and the steps in Claude Code
- [Code](#code): where the steps are
- [Build and tests](#build-and-tests): the suites and what they need

## Client and engine
- They talk over a named pipe, one JSON message per line. Its name holds the SID of the user, the number that Windows gave the program file, and
  its time stamp: a new version gets a new engine, and so does a copy in another folder. The old one sees that another file has taken the place
  of its own, and ends as soon as nothing is left to do. A file in use can be renamed, so an update does not have to wait for it.
- Only the user who started the engine can open the pipe, no program with fewer rights than the engine, and no other computer. Any program could
  make a pipe with this name first, and a request holds all that gets typed: so the client sends nothing before it has seen that the process
  behind the pipe runs from its own file, for the same user, and with the rights of a normal program at least. So a client that runs as
  administrator can use the engine of a normal one; the other way round it says that the engine has more rights.
- The engine takes 64 calls at a time, and a request of at most 1 MB. A call beyond the 64 waits 5 s at
  most and then fails with "the engine is busy". A longer request is cut off.
- A request goes out once. When the engine stops in the middle, the client says so and never sends it again.
- A new process inherits exactly the handles that it needs (`start.rs`). Else the caller's shell would wait for the engine.
- The client starts at every call, so it loads only `kernel32`. All other DLLs come when the engine or the view first uses them: `build.rs` has
  the list. The C++ runtime is inside the program, because not every PC has it. Every DLL comes from the folder of Windows, never from beside the
  program, where somebody could have put one.
- `offhandy mcp` (`src/mcp.rs`) is a client that stays: an MCP server on stdin and stdout for programs without a shell, with one tool that takes the
  same words. The answer holds the picture of `--look` itself. When a call is canceled or the program ends, its later steps do not happen.
- `offhandy doctor` (`src/doctor.rs`) says whether the PC has all that Offhandy needs. It changes no setting and opens no window, but it
  starts the engine, and that makes the folder `.offhandy` when there is none.

## Where its things are
`.offhandy` in the folder of the user, or the folder that `OFFHANDY_HOME` names: `bin\offhandy.exe`, `chrome\` (the profile of its Chrome; `chrome-edge\` and so on when its window runs in another
browser), `settings` (`offhandy config`, `src/settings.rs`: read again whenever it is needed, and a line that nobody understands counts as the default), `notes.md`, `places.md`, `faults.md`, `pictures\` (what `--look` saves, for five minutes and never longer than the engine: `src/engine/pictures.rs`), `downloads\`
(what Chrome saves, until it is complete). Not in AppData: Windows shows packaged apps, and what they start, a private copy of new folders
there.
Other settings are only for tests, and a release does not take them (`TEST_HOOKS` in `src/name.rs`): `OFFHANDY_DOWNLOADS` (the folder for
downloads), `OFFHANDY_CLOSE_AFTER`, `OFFHANDY_DOWNLOAD_LASTS`, `OFFHANDY_SESSION_LASTS` and `OFFHANDY_SESSION_WAITS` (the seconds
that the windows of a finished job stay, that a page stays for a download, and that the windows of a session without `--done` stay
after its last run, without and with a click or typing there; the last one also counts from the moment when the user has left a page),
`OFFHANDY_CHROME_ARGS` (a JSON list of switches for Chrome, and of orders for the engine such as `--offhandy-hidden`),
`OFFHANDY_VIEW_CAPTURE`, `OFFHANDY_VIEW_SCALE` and `OFFHANDY_CRASH` (`hands` crashes while it holds a button or a key).

## Websites: Offhandy's own Chrome
- The installed Chrome, or without one Edge or Brave (first the one that has a profile already), or what the setting `own-browser` names, each with a profile of its own (`browsers::own`). The
  tool changes no setting, because this one names a program that starts; an agent that may use an app such as Notepad can still write the file. The engine refuses a folder that is, holds or lies in the profile of the user's Chrome, Edge or Brave.
- Only one Chrome can use a profile: a second one hands its start over to the first and ends. So of several copies or versions of Offhandy, one
  at a time can have pages open. The engine of another one waits 12 s for the profile and then says so.
  A Chrome that has no window any more is on its way out, and gets 45 s.
- Driven by the DevTools protocol over a private pipe: `--remote-debugging-pipe` and
  `--remote-debugging-io-pipes=<read handle>,<write handle>`, messages end with a NUL byte. Only these two handles are
  inherited (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`). Never `--remote-debugging-port`: any program on the PC could use the
  user's sign-ins through it.
- Websites can see that this Chrome is automated (`navigator.webdriver`). That stays so: no switch or script hides it.
- Switches: `--disable-backgrounding-occluded-windows --disable-renderer-backgrounding
  --disable-background-timer-throttling --disable-features=CalculateNativeWinOcclusion --no-first-run
  --no-default-browser-check`. Without them a covered page needs 5 s for three fields, with them 21 ms.
  `--allow-pre-commit-input` too: Chrome drops clicks before the first paint of a page without a word (0 of 40 arrived,
  with it 40 of 40).
- An answer of Chrome to a click or a key does not say that the page got it. Until Chrome has drawn a frame of another site, it gives the
  clicks for the frame to the page around it (8 of 15 first clicks after a start). So the mouse first moves there until the frame notices it.
  Each document tells through `page.js` what comes to it (`offhandyCame`), and a click, key or text that did not come to the right one is an
  error.
- Chrome shows no file dialog, ever: it would open in front of the user. Every click, key, text and drop goes
  through `Chrome::input`, which sends only when Chrome has confirmed `Page.setInterceptFileChooserDialog` for the page and
  all its frames, and that it names each new frame. Without that the step fails and sends nothing. This covers
  `showSaveFilePicker()` too, and with `--enable-features=PdfUseShowSaveFilePicker` also the PDF viewer, which else saves a
  filled form with a dialog of Windows.
- Downloads: `Browser.setDownloadBehavior` with `allowAndName`, so Chrome never asks where to save. This holds for all of Chrome, also for the
  packages that it fetches for itself with a new profile, up to 33 MB each. So it saves in a folder of Offhandy, and the engine moves a file
  that a page has asked for to the user's Downloads folder when it is complete. There it gets its name, with a number when there is one with
  that name: `allow` would write over it. An empty file takes the name first, so two downloads at the same moment do not replace each other
  either. The output names the file. What is left in Offhandy's folder goes when the engine starts, and when Chrome has ended.
- A link to another program (`mailto:`, `tel:`) is refused before the click, also in a drawing, an image map, a frame and a form: that
  program would open in front of the user. What a script of the page does with such an address comes later: `page.js` stops it in the
  `navigate` event, and the output names the address. `window.open`, a frame with such
  an address and a redirect of the server get past that.
- `Emulation.setFocusEmulationEnabled` on every page, so that it has the focus for itself while the user types elsewhere.
- The window opens without activation (`STARTF_USESHOWWINDOW`, `SW_SHOWNOACTIVATE`) on the leftmost side screen, in the
  upper right part of its work area, or [beside the windows of the user](#split-a-screen) there. The engine never raises it later, never moves it when the user moved it, and
  never closes a tab that the engine did not open.
- A page can open a small window at any moment, also between two runs. `watch.rs` sees each new window of this Chrome with
  SetWinEventHook and puts it at once beside the place of the page's window, or behind all others when there is no side
  screen. Chrome itself shows it for about 3 ms before that. All that a page opened belongs to it (`Target::root`) and closes
  with it.
- One Chrome for all sessions, one window per session, and one more for each `--new`. A session is one conversation (`CLAUDE_CODE_SESSION_ID`, `CODEX_THREAD_ID` and
  `ANTIGRAVITY_CONVERSATION_ID`, all that are set),
  or an agent in it that begins its calls with `--as NAME`.
  The engine closes its page 45 s after `--done`, at once with `--close`, and both count only after a run without a
  failure. A page with a download that still runs stays until it is complete, also when it has closed its own window: when the last window
  closes before that, Chrome asks the user whether to stop it. After 10 minutes, or a minute without news, the engine stops it with
  `Browser.cancelDownload`. The next run says what became of it, also when Chrome, the server or the user has stopped it. The windows of a
  session that never says `--done` close 10 minutes after its last run, unless a run with `--every` looks at them. A page in
  which steps have clicked or typed stays for an hour: there the agent can wait for the OK of the user, and what was filled in
  would be lost. A page that the user has had in front (`Chrome::visits`) stays too, until an hour after they have left it, also after `--done`:
  they can have typed there, and then fetch a code. The visit counts until steps click or type there again, or `--open` loads another
  address: a run that only looks, or that begins with `--new`, does not end it. For the next run the page counts as filled in. While the
  user is in a window of this Chrome that no page knows, no page closes: a page can have opened that window since its last run, and would
  take it along. `--close` closes a page of theirs at once, and a new version of the program file closes all pages.
  When no page is left and no download runs, the engine ends Chrome with `Browser.close`. Before the engine ends, it closes Chrome. While the user has a tab of their own in this Chrome, both stay, also after that time.
- `--sign-in URL`: the user signs in themselves. It fails while another session has a page that has not had its `--done`, or that the user
  has gone into since then. The engine ends its Chrome and starts the same profile WITHOUT the pipe,
  as a normal window at that address. Until that window is closed, `--open` fails with a text that says so. The engine
  never reads or types anything there. Brave opens the pages of its last window again, and Chrome and Edge do by a setting or a policy. The
  engine would take them for tabs of the user and never close them. So it deletes `Default\Sessions` and `Default\Sessions_Encrypted` in the
  profile before each start. The cookies are not in these folders.

## Steps
`offhandy --help` describes them. The words of the output, the refusals and the exit codes are an interface: skills and notes rely on them.
NAME can always be `@12`, `Name`, `Name#2` or, for `--click`, `--right`, `--double`, `--hover` and `--drag`, `"X,Y"` in the last `--look`, while the page is the same
document and of the same size, and nothing around the place has scrolled since then. (A drawing that moves without scrolling is not noticed,
and no box that scrolls around a frame.) Where a control is called "1,000" too, the step takes neither. (`--tap` is a `--click` that uses the mouse at once in an app. On a website the two are the same.) A WINDOW that is no app can be the title of a page of this
session: a part of it for looking and opening, the whole title for all else. When none fits, nothing is done.

### Names
- Controls come from `Accessibility.getFullAXTree` (also of frames; frames of other sites by `Target.setAutoAttach` with
  `flatten`). Roles get the type names of UI Automation (Button, Hyperlink, Edit, ComboBox, ListItem, TabItem, ...). A number
  stands for a backend node of a document; it is refused when that document or node is gone, and also when another text stands before it
  than in the output that named it (`Place`): a page can show the next row in the same elements. On a page the error names the controls
  that have its name now, when they are at most 6, each with its number. One that stands at another place gets a new number, in an error
  and in a list too (`number`): a step that is only repeated must not press it.
- A table row is one line in a list, `DataItem "A-12" | "Paid" | @7 Button "Edit"`: its cells, with the controls in them (`Rows`).
- Every name counts from the start of a word: "Sign in" is not in "Design inspiration". In Chinese, Japanese, Korean, Thai and the like words
  often stand without a space between them (`runs_on`), so there a name counts from each letter.
- A text of `--wait` with 5 letters or more that begins with a small letter also counts from the second letter of a word (`awaited`): "ancelled" is
  in "Cancelled", but "ready" is not in "already". Models leave out the first letter so that its case does not matter. A text with a capital is a
  whole word: "Locked" is not in "Blocked". "locked" is, so the output names the word that was found (`found_for`).
- A part of a name is enough, but not while the page waits for an answer to the last action (2 s at most): that can bring the whole name.
- `Name#2` is the second of the controls that the error for the name alone lists. Where controls have numbers of their own, "Issue #2" beside
  "Issue #1", it is only a name.
- A button goes before a field, an image or a text of the same name (`CLICK_ORDER`), and a drop-down before a field.
  Two controls that both react to a click, or for `--set` and `--type` two fields, are refused with their numbers, also when their kinds differ.
  One that lies in the other and has its name is one control with it (`apart`).
- The entries of a closed drop-down count only after 1 s, and not while the page loads: a button of that name can still come.
- When no usable control has the name for 0.4 s, `--click` takes a text or an image that the page marks as clickable, also by a part of its name.
  After 1 s it takes any text or image, but only by the whole name, because a heading can contain the name of a button that still loads.
- When nothing has the name for 5 s, or for about 1 s when the run has only looked so far and the page stands still, the error names
  at most 5 usable controls that could be meant: first those that share words with it, then those that are written in a similar way. Never a password field.

### Clicks
- A click: scroll into view, wait until the place is steady, check by `DOM.getNodeForLocation` that nothing covers it, then
  a trusted mouse click. Exactly one click per step, also when the page does not answer: then the step fails and says so. Covered or without
  a size: say what covers it, do nothing else.
- A page can move the control away before the press, or between press and release: then Chrome gives the click to something else, or to nothing.
  So `page.js` tells whether the click event came to the control itself. If the press hit nothing that takes clicks, because the control had
  moved, the step aims once more. Else it fails. A control that goes away, hides or changes its state at the press needs no click event.
  One that is drawn anew counts as the same only when the removed parts around it have the same text, so a button in another row does not.
- When the page replaces the control during a step, the step begins again by itself only if it has sent nothing yet: no click, key, text or
  value (`Session::sent`).

### Text, fields and files
- Text: focus, select all, then real key events for short text and editors, `Input.insertText` for long text; then read the
  field back. Never a password field, and no key there. DevTools tells whether one is in a closed shadow root. No key goes there either
  when a frame of another site is in it: nobody says what has the focus. When no frame says that, no text is sent.
- After a text the page gets 20 ms without a change before the next step goes on: it can move the focus or draw its fields anew. Where no script
  listens for anything that a key brings (`hears_keys`, `DOMDebugger.getEventListeners`), nothing of that can come: then the next field is typed into
  at once, and found in what was read before, unless the page has changed since then or that was 100 ms ago. 12 fields took 0.58 s without this
  and without the early reading (`settle_early`), and 0.25 s with both. On a page that listens it is 0.44 s. All three times are measured with the live view off.
- Many pages wait until nobody has typed for 0.2 or 0.3 s before they draw the rows that fit, and nothing tells of such a timer. So a `--list`,
  `--read`, `--look` or `--save` less than 0.4 s after the last letter waits for the rest of that time (`before_look`), but only on a page
  that listens for keys. After a step that has led to another page, the first look waits for that page as after `--open`, 3 s at most.
  Not after a `--wait` that has seen its text.
- A big React form draws all of itself again for each input event, and the next letter waits for that. With 60 ms for each event, 286
  letters took 17.2 of 17.6 s, and 0.5 s in all on the same page without that work. No way to send letters is faster, so there must
  be fewer events: when a page needs more than 20 ms for a letter, `send_letters` sends the words of a plain field in pieces, as the
  keyboard of a phone does, one input event for each. Digits stay keys (masks), and so does each sign until the field has kept
  it once (tags), and the last letter (pages that listen to keys). The field must show exactly the text so far before and after a
  piece; else it gets keys only, from the start if it took the piece in another way. Editors and fields with a list always get keys.
- A field may show a typed number in its own groups (`same_number`): spaces, brackets and hyphens between digits do not count. A
  sign, a comma, a point or a digit less is an error.
- A field with a list: only an entry of the list that it names (`aria-controls`, `aria-owns`) counts. When it names none, a new entry does, but
  a cell of a table only while the field says that its list is open: a table can show what someone types.
- A plain `<select>`: set the option in the page and send `input` and `change`, once each. No key opens its list, which would lie over
  the windows of the user: `page.js` says before each key and each text whether it has the focus.
- File upload: `Page.setInterceptFileChooserDialog`. After a click opened the chooser, `--set "File name:" PATH` followed by
  `--click Open` gives the files with `DOM.setFileInputFiles`. `--set NAME PATH` on something that is no field for files drags them there
  (`Input.dispatchDragEvent`). It lets go only when the page has taken `dragover` as its own: else Chrome opens the file in a new tab.
  Many pages take it everywhere, only to keep files away, so the output asks for a look.

### Waits, pages and tabs
- After an action: wait until the page is quiet (DOM changes and requests), with a limit, then tell what is new.
- A page that loads for long is no problem here: the controls are there while it loads, so nothing is ever stopped.
- `--wait "A|!B"`: B stops the run only when the window shows a name with it more often than before the last action of the same run
  (`Old`). The names are read when the action has found its control and before it does anything, and only when such a wait
  follows. Without an action before it, and after `--open`, each B counts.
- `--gone` takes a text for gone only when two looks, with the wait for a quiet page between them, do not find it: a page on its way to the next
  one has no text either. A look at a window or a frame that does not answer, or at a page with an open dialog, counts for none of them.
- `--reload` would send a form again when the page is the answer to it. So the engine keeps the numbers of the requests for a page and whether
  they sent a form (`Link::asked`), and refuses. A new tab sends its first request before the engine hears of it: there `--reload` goes to the
  address of the page, which never sends a form.
- `--back` and `--forward` have come when Chrome has a new document or the wanted entry of the history: the old page can change its address
  while it goes (`history.replaceState`), and that is not the next page.
- `--tab` does not bring the tab to the front of its window: `Target.activateTarget` can take the front from the user. Every page has
  `Emulation.setFocusEmulationEnabled`, so a tab that lies behind another one is drawn and takes clicks and keys.
- `--every` never does a click or a text twice (`Run::rest`): after a look that has sent one, the next looks begin behind it, on the page as it
  is. When such a look fails for another reason than its `--wait`, it is the last one.
  `--start` happens once too (`Run::started`): the next looks work in the windows of that app, and when it has closed they fail.
- A run with `--every` keeps its window as long as it runs (`Watch`): `--open` in another run of the session gets a window of its own, and `--done`
  and `--close` there leave the watched one alone. No look takes the page of the others, and the end of such a run ends only what it has looked at.
  When a step has clicked or typed in the page of the session (`Page::used`), a run with `--every` that begins with `--open` loads its address in
  another window. "page" still means the first one, and the next run of that kind takes the same window.
  In the user's Edge and Chrome a session has one window, so there steps of another run that act or open are refused, and `--as NAME` gets one.
- A `--wait` of 60 s at most ends early when nothing has changed for 12 s. A request that the last action has sent holds it, but only in the
  first 10 s: it can stay open for good. One that was there before the action, such as a stream of news, never does.

### Scroll, save, clipboard and dialogs
- `--scroll` moves the part in `page.js`, so no wheel is needed. Without a NAME it takes the page, or its largest part that scrolls when the page
  itself stands still or moves by less than a tenth of the window. At the lower end it waits 1.5 s for more, and 10 s while a request runs.
- `--save` uses `Page.printToPDF` and `Page.captureScreenshot`. A page of more than 16,000 pixels goes only into a .pdf: Chrome draws a
  longer picture wrong.
- `--clipboard` (`clipboard.rs`) is the one step that needs neither a page nor an app. The clipboard is open only while the data is copied, and
  what another program holds open is tried for 1 s. Reading is refused when the program that has filled it says that it is secret
  (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory` with 0) or is a password manager.
  An app copies a moment after the click, so a `--clipboard` behind an action waits up to 1 s until the number of the clipboard
  (`GetClipboardSequenceNumber`) changes from what it was before the first action, and fails when it does not: what is there can be private.
  Before the clipboard is opened, the window that has filled it must answer. When that hangs, Windows waits up to 30 s for its data, and
  nobody could copy or paste. A text that is put there is read back. No text of it goes to the card, the
  notes or the list of faults. With `--every` a text goes there only once. The keys for copy, cut and paste stay refused in pages: they
  would do the same without saying so.
  When a step has replaced what the user had copied, as a click on Copy does, the output says so (`Before`). A false note would be worse than
  none, so there is one only when a program of the run has filled the clipboard, another one had filled it before, and the user cannot have done it: they
  have touched nothing since the step began, or it took less than 2 s and that program was in front neither before nor after it.
  Tests: an invisible desktop has the clipboard of the user. So the unit test works in another window station, and the case `clipboard` is in
  `tests/real_tests.py`.
- A dialog of the page (`alert`, `confirm`): its text goes to the output; `--click OK` or `--click Cancel` answers it. "Leave site?" is
  answered with leave when the job itself goes on to another page. In a browser of the user it does not even come up then (`leaves` in `theirs.rs`).

## Desktop apps
`src/engine/app/`, for every run whose WINDOW is not `page` and that has no `--open`, `--new` or `--sign-in`; also for apps made
with Chromium and for the user's own browsers when a WINDOW name asks for one, or `edge` or `chrome`.

### What a step may do, and when
- UI Automation where the app notices it, else window messages. Nothing in this folder can take the front, the focus, the
  keyboard or the mouse. UI Automation itself can: for many classic controls Windows answers `Invoke` or
  `LegacyIAccessible.Select` with SendInput and SetForegroundWindow. So it may use only the classes that are known to do without
  (`without_mouse`); the others get messages or fail, and `focus` fails for all classic controls.
- A notification on the screen is a window of `ShellExperienceHost`, which `EnumWindows` leaves out, so `notifications` asks for it by its
  class. Its title is in the language of Windows, the name of the program is not. It never takes the front. It shows the name of its sender only as
  one of its texts, so it is refused when one of them names a program that is for the user only, and nothing presses its buttons. Those in the
  notification center are not on the screen until it opens, and it would open over the windows of the user, so nothing reads them.
- Chromium takes keys and clicks only in an active window. `WM_NCACTIVATE` and `WM_ACTIVATE` as messages make it act as one,
  and `--done`, or 45 s without a run, takes that back (`Changed`). The window in front is active already: it gets neither.
- Two questions decide what may happen in a program of the user.
  - Whose place is a window (`user_is_in`)? The user's, while a window of its program is in front and their last key or mouse input is less than
    2 minutes old (200 s for a window of `edge` or `chrome`, see below). Then it is not moved, covered or closed.
  - May a step act there now (`is_busy`)? In the window in front and its dialogs it may, except while the hands of the user are at work: a key in the
    last 3 s, or a button of the mouse that is down or was so in the last 0.5 s. A mouse that only moves does not count, and neither does a
    key that the app itself has pressed. One from another program counts, because dictation and remote control write that way.
- While the user types there, only checkboxes, radio buttons, list entries, tabs, values and reading work at once. All that needs a click, a
  key or an active window waits until they pause (`free`), 10 s at most in a step, and then fails and sends nothing. `free` stands before every
  single action. When a part of the step is done already, it does not wait but stops, because their keys can have changed what comes next. Only a
  text goes on after a pause, when its field still has the focus and shows exactly the letters so far (`goes_on`).
- When another window of the same program is in front, the first question decides the second one too, and the step fails at once. All windows of a
  thread share one focus. Measured with classic controls: a click on a button in one window made it the active one, and the next letters of the
  user in the other window went there. In Chromium the message that makes a window active does the same.
- Chromium itself calls SetForegroundWindow once at each click that comes as a message. Windows refuses it while the user is
  active; else [the watcher](#the-front-window) gives the front back.
- A click with the mouse goes to a place, and a page can move at any moment. So all that takes time comes before the look at the place
  (`press_on`). Chrome's answer to that look is about one drawn frame old: in a page that jumped every 40 to 100 ms, the clicks missed that came less
  than about 20 ms after a jump. More looks right before the click changed nothing (79 misses in 216 clicks, 81 without them). A look after the click
  does not help: a button that the click itself moves gives the same answer as one that was missed.
- One session at a time acts in a program (`hold.rs`). Another one waits up to 20 s for it, until its run or its next `--wait`.
- A run stays in the programs that its WINDOW meant at the first look, whatever opens later with a name that fits.
- When no title and no program has the WINDOW, and no page of this session has it in its title, the FileDescription and the
  ProductName in the files of the programs count (`by_name_in_file`): 7zFM is "7-Zip File Manager". Only one program may fit, and
  none that is for the user only. The output names the program, and `--close` leaves such a window open. When only a part of the title of the page
  has the WINDOW, a step that changes something fails, and the error tells the title of that program's window.
- No call waits for a window of another program without a limit: messages have a timeout, UI Automation has its own (3.5 s to connect, 20 s for
  an answer), and the rest is in `win::limited`. What comes after 3 s counts as no answer: when UI Automation gives up, it tells only the frame
  of the window, and nobody would see a password field in that.
- Some programs work on a click inside the call of UI Automation, also on the dialog that it opens, and until that closes they answer no other
  question, in none of their windows. Measured with Qt 5.15 and 6.12: a button of a toolbar did so, a plain button did not. So the click goes
  another way in Qt: through the older interface for screen readers (`older`), where the program goes on answering. Everywhere else an action has
  a thread of its own (`apart`), and after half a second a new window is enough. It counts only when it has the same main window as
  that of the action, when that one is out of use or has gone, or when it has no title bar, because a menu of Qt belongs to no window: a reminder of the
  same program says nothing about the action. Then `replies` asks whether the program still answers. When it does not, a thread goes on
  asking, and until it has an answer every look at this program ends at once (`is_silent`). Else each one would wait 3.5 to 20 s, and a run
  has many. Pictures and clicks at a place need no answer, so they still work. Keys and texts from the picture do not: nobody could tell a
  password field.
- An action is sent once. One other way follows only when the first one had no effect at all: the control shows none, and the window has
  reported no change. An entry of a page that a click does not select within 1 s gets one click of the mouse. An entry in the list of a field
  gets one other way of the three that such lists know (click, mouse, Enter), a drop-down that stays closed one click, and the first letter of a
  text is sent again when the field shows nothing for 2 s. The one exception: a drop-down whose list closes again by itself is opened once more.
- A list or a field of a page that has just opened can answer 0x80131509 (invalid operation): it is not ready and has done nothing. `use_pattern`
  asks it again for 1 s at most, and only while the window has reported no change. Never a button: an exception in the code of a .NET app gives the
  same number, and that code can have done a part of its work.

### Text and keys
- A browser tells where the focus is only when its page has worked through the letters before. So 10 letters go out at a time, and the next ones
  wait until the field shows them and still has the focus (`send_text`): when a page moves the focus to a password field, no more than 10 get
  there. A field with a value that shows nothing new for 5 s ends the step; only what has no value, such as a game or the cells that an app
  draws itself, gets the rest without that. A long text for a plain field goes in as its value, but its first and its last letter as keys: a
  value gets past the longest length that the page allows, and a field that is full takes no key.
- After a Tab key a step waits until the focus has moved or the window has changed, 3 s at most, also when it is the last key: a busy page moves
  the focus late, and the next key would go where nobody knows. Else the step fails. A classic control gets no Tab key, because only the message
  loop of its program moves the focus, and that never sees a key that comes this way. Other keys have this wait only before the next key, and
  only in a page that has a password field, or for Enter and space in a field or on a button. When a key has no effect, that is no fault, and
  the same key does not wait so long again.
- "page" means the control with the focus. Its keys and letters go to the window that hears them (`ear`): its own for a classic control, and one for
  each part of a window in WinUI. Qt hears none. When no control says that it has the focus, but Windows says that the window itself has it, the keys
  go there (`draws_focus`): LibreOffice names no focus after the first letter in a cell. That is only for a window without child windows, and
  not when it has a password field. While a dialog keeps the window of an app out of use, "page" and `--look` mean the dialog,
  also one without a title when no other has one. A step that has put the window out of use waits up to 1.5 s for its dialog. Then a whole
  `--list` and the news have only one line for the window behind it, and a control that both windows name is the one of the dialog.
- Enter goes to a window without classic controls as `WM_KEYDOWN`, and its letter (`WM_CHAR`) follows only when the window has shown no change
  for 0.13 s (`has_heard`): some programs that draw their cells act on both, and one Enter would go down two rows. A Tab key in such a window
  counts when the window looks different.
- A dialog without a title that is the active window of its thread holds the window behind it, also when that stays in use (`bare_dialog`), as the
  question of LibreOffice about the format of a file.
- F1 to F12 (`press_in_window`) are posted to the main window, or to the dialog that has taken it out of use: most programs take such keys in their
  message loop, which never sees a sent message. A menu entry that has the key comes first, as for ctrl+s.
- Shortcuts with ctrl cannot be sent in the background. When no menu names one, the error names the button that does what the keys do in nearly
  every program (`USUAL`), or else the menus that are closed.

### Rows and lists
- A row of a list, a table or a tree is one line with its cells, and any of its cells finds it. Rows that are all called like their class
  or by their number get the name of their first cell.
- Many programs make a row only when it comes on the screen. So a name that nothing shows, or that is only a part of the name of a row in sight
  or one of its cells, is looked for in the whole of each long list (`rows.rs`): the list itself hands out its rows without moving
  (`ItemContainer`), or the look goes page by page and puts the list back. Only the row that a step needs comes on the screen.
  When two rows fit, also in two lists, the step fails and names both.
  It also fails when the time (20 s, or up to 60 s when the look will be through by then) ends before the lists do, when a list stands before
  its end, or when a window does not answer, and only one row was found: the rest can have a second one. A row in sight with the whole name is taken all the same.
  A list can move late: until its row is in sight, another row that has the text only as a part is not taken. When the row does not come, the
  step fails.
- Some programs give a control another id at each look. Then a number means the control of the same window, kind and name at the same place.
- A number such as `@12` also knows the last text before its control that the window has only once. When another such text stands between the
  two, which did not stand there before, the window shows another row in the same controls, and the step fails and says which.
- `--list` with the name of a list, a table, a tree or a group also gives what is in it (`box_of`, for apps and for websites), with the limits of a
  list without a word. When another line has the word too, it is a search, and only the lines with the word come.
- A list that a click opens lies over the windows of the user, so it closes at the end of the run (`close_lists`).

### Pictures and places
- `--look` keeps the picture in memory. A place in it counts only while the window, its page and the pixels around the place are the same.
- Text in a picture (`words.rs`): when one complete look finds no control with the name (in a page, in a window with a list and right after another
  step only after 1 s, because it can still come), `--click`, `--double` and `--right` look for it in the pictures of the
  windows, from the front to the back, with the text recognition of Windows. They click there as at a place "X,Y". The name must be whole words
  of one line. Any control that has the name wins, also a disabled one. `--wait` and `--gone` do the same in a window that names fewer than 8
  controls. `--read` and `--list` do it when the controls do not have the text. The picture has its full size: in a smaller one the recognition
  failed. When no line of it fits, a second one follows, three times as large: Windows leaves out short words in letters of 12 pixels, such as
  "Next" on a button. Of 95 texts in windows of real programs it read 80 in the full size, 92 also with two times and 93 with three. A window
  with more than 4 million pixels gets no second one, because that would take more than a second. The languages of the user come first, then
  English, because the one for another language read "FILE" as "HLE". What stands in a password field is
  left out. When Windows finds the lines tilted, it gives the places in a turned picture, so they are turned back.
- When nothing in an app has the name, not even a control that is out of use, the same answer has the picture of `--look`, so the next call can click.
- `--click "Layers=306,41"` (`remembered.rs`) clicks at a place in the picture and gives it a name. The line in `places.md` is
  `- "Layers": 306,41 HEX (2026-12-28)` under the heading of the app: the real pixels from the nearest corner of the window, below 0 from the right or the
  bottom, and the light of 12 x 12 cells of 3 x 3 pixels around it, as it was before the click. Later `--click`, `--double` and `--right` look there after
  one complete look without a control of that name, before the text recognition. They click only while the cells are alike. A button that
  lights up and a text cursor that blinks do not count, so a sign that differs from another one only by a narrow upright line, as + from -, looks the same.
  Of 42 signs of Windows with 16 pixels, 3 of 1000 pairs looked alike. With cells of 5 pixels it was 20 and more. Nothing is stored after a step that
  changed nothing, where the window is empty, at a password field, in WPF and in the user's browsers. A row can move while another one
  with the same sign takes its place, and the cells do not tell it. So the texts say: name only what always stands there.
- Some apps that draw themselves name a button and say that it is enabled, but give UI Automation no way to press it. When only one has the name, the
  click goes to the place that the app gives it, by messages. A disabled one stays out of use. A button that UI Automation could press only
  with the mouse of the user gets the same click. A link of that kind is refused, because it mostly opens the browser of the user in front.
- A click at a place (`place.rs`) goes to the child window that `WM_NCHITTEST` names there. The messages are posted: a list waits in its own
  message loop for the button to go up, and would never see a sent one. Many programs ignore such clicks, so the step compares a picture
  from before the click with one after it, and fails when nothing is new. A text cursor that blinks does not count. A change is a sign and no
  proof, so the output only says what looks different, and that a window changes by itself when it does so before the click too.
  One exception: when the program took hold of the mouse at the press, and a control there says that it has the focus, the output says that the
  window took the click but looks the same, as with the cell of a table that was chosen already. To see that, the button stays down for a moment.
  With the mouse of the user over the program it goes up at once, because a move could begin a drag and drop, and the exception does not count.

### Menus
- Menus (`menu.rs`): a classic menu bar is read from its handle and stays closed. The app gets `WM_INITMENU` and `WM_INITMENUPOPUP`, which
  make it bring the menu up to date, and then the `WM_COMMAND` or `WM_MENUCOMMAND` that a user's choice sends. The app does not
  answer that, so the output says when none of its windows has changed. Every other menu opens by `Expand` and closes at the end of the run.
  Until its window closes, the session knows the entries that it has shown and their keys. Two entries with one name are not guessed. The name of
  one of them alone opens its menus again, but only when nothing in the window has this name, also nothing that is disabled.
- Context menus (`context.rs`): `--right` posts the messages of a right click to the child window at that place, and Windows makes `WM_CONTEXTMENU`
  of them. When no menu comes, a classic control gets that message once more by itself. WPF asks Windows for the mouse, so there the control
  gets the focus and the menu key. WinUI gets `ShowContextMenu` of UI Automation. A classic menu is a window of the class `#32768`: its
  entries come from its handle (`MN_GETHMENU`), and `MN_BUTTONDOWN` and `MN_BUTTONUP` take one, as screen readers do it. UI Automation would use
  the user's mouse for that. The menu closes at the end of the run and before each step that is no click for one of its entries: a classic one by
  `WM_CANCELMODE`, any other by Esc. While it is open, a name that it does not have fails: a button of the window can have the same name, and
  "Delete" of File Explorer deleted a file that way. The session knows the control and the entries until another step acts, and opens the menu again
  for one. Programs use the controls of a row again for another row, so the control must still stand where it stood (`list::Place`), its row must have
  the same cells, and as many rows must be chosen. A place in a picture tells none of that, so its menu opens again for nothing.
- A new window counts as the menu only when it has no title and belongs to a thread of the window that was clicked: File Explorer has one program for
  all its windows and the taskbar, and the menu there can be the user's own. The menu of a file in Windows 11 has two windows, and only one has the row
  of icons. "Show more options" closes both and opens the older menu, so it counts as an entry that opens a menu; its id is the same in every language.
- In the tree of folders of File Explorer a folder that is chosen opens, and a posted right click asks for the place of the user's mouse. So there
  the menu comes by `WM_CONTEXTMENU` alone, and nothing is chosen. A text in WinUI gets no `ShowContextMenu`: the number in Calculator ends the program.
- An entry that opens what `src/refuse.rs` has, such as "Open in Terminal" in File Explorer, is refused before a click or a key takes it (`verbs.rs`).
  Its name comes from Windows, so it works in any language: the verbs in the registry whose command starts such a program, with their names through
  `SHLoadIndirectString`, and the entries that a package adds, as Windows Terminal does. Its own code tells their names (`IExplorerCommand::GetTitle`), in a
  process of Windows. These names count in the menus of each program. The names of the refused apps, as they stand in "Open with", and the verbs of one
  type of file count only where a program shows files: in another one "Run" can mean anything. The engine reads all this once. It does not
  know the entries that an extension of Explorer (`IContextMenu`) draws itself, and not the apps in the dialog "Choose another app".
- A right click in a page goes through DevTools. `page.js` stops the event where the page has finished with it, so that the menu of Chrome does not
  open. The page sees it untouched, because many libraries do nothing when somebody has stopped it before them. When the page keeps the event even
  from `page.js`, the menu of Chrome does open, and the step closes it at once.

### Double clicks, files, scrolling and drags
- `--double` posts the messages of two clicks (`twice` in `place.rs`). The second press is a `WM_LBUTTONDBLCLK` only for a window whose class asks for
  it, as Windows does it. File Explorer opens the entry by UI Automation instead. A step in WPF fails before anything is sent.
- What runs is opened by the user only (`files.rs`): in File Explorer and on the desktop a double click, Enter and "Open" or "Run as ..." in a menu ask
  the view for the files that are meant (`IFolderView`), because the row shows neither a hidden ending nor where a link leads. Refused is what
  `AssocIsDangerous` names, Python and Java files, and what a program for a console opens. When Windows does not answer, nothing is sent. `hands`
  asks the same, and leaves enough time between two clicks there that they are no double click.
- `--scroll` in an app (`scroll.rs`) uses UI Automation: the control, what is in it, or what it is in. Without that it posts the message of a scroll bar or
  of a wheel, and compares pictures. A wheel would also turn a slider or a drop-down under it, so there the step fails before it is sent.
- `--drag` (`drag.rs`) posts the press, 16 moves and the release to the child window at FROM, or to the window that has taken the mouse by then. After
  each message it waits until the program is done with it. The button goes up in any case: when something stops the way, where it went down, so
  that most programs put back what they have moved. So a button is refused: there it would be a click. The step ends well only when a picture shows
  something new at the end of the way, compared with two pictures from before, one with the mouse at each end: many programs light up what is under
  it. When the window changes there by itself, or only elsewhere, or when a window opens or closes, the step fails and says so. TO is looked for
  before FROM, because it can come late, and right before the press both must still be where they were found.
- A program can answer a press with a drag and drop of Windows (`DoDragDrop`). Measured in Windows 11: it follows the posted messages too, but one
  move of the real mouse over a window of the same program drops at the cursor of the user. Over another program the real mouse does nothing to
  it. Esc ends it without a drop. So `--drag` refuses rows, files and texts before the press, also those without a name, and it refuses when the user
  moves the mouse over the program. When a look at the window gets no answer, it refuses too. An Esc can come too late, so the step never says that
  nothing was dropped. Anything else that begins such a drag gets Esc at once: the window of the class `CLIPBRDWNDCLASS` has the mouse then.
  Chromium begins it at any time after the press, so its apps are refused, and its pages in the windows of other programs.
- `--hover` does not work here: the program asks Windows where the mouse is, and that is the user's.
- A new name for a file in File Explorer (`rename`): the command of the view of files opens the field, then come the text and Enter. No focus is sent
  to that field: it closes when its window is not the active one. The value of the cell would do it too, but a question of Explorer about the name
  holds that call, and nobody could read the question. The field must lie in the row of the file: one can still be open on another file. A row
  with the new name proves something only when there is one more of them than before Enter. Where Windows hides the endings of known file types,
  Explorer puts the hidden one behind the new name (measured: "new.txt" became new.txt.txt), so a new name with such an ending is refused, unless
  the shown name ends with it too.

### Windows: side screen, close and size
- A window that others cover goes to the side screen and comes back with `--done`, or after 45 s without a run. One that is minimized stays so (`show` in
  `desk.rs`): the user has put it away, and controls work there by UI Automation. A step that fails there says that `--size restore` can help. What the user has open
  there [makes room](#split-a-screen).
- `--close` (`close.rs`) posts `WM_SYSCOMMAND` with `SC_CLOSE`, which a click on the X sends too, also to the frame of an app from the Store. Then
  it waits up to 5 s until the window is gone, hidden (an app that goes on beside the clock) or asks something: a new window of the program, or a
  new button in the window itself. A window that a dialog holds gets nothing, because its X does nothing either. The desktop belongs to Explorer
  and would ask whether to shut down the PC, so it is refused, and so is a window of the user's browser that no job has opened: its tabs can be
  theirs. The other browsers are known by their names. In a run it is a step of its own behind the others (`Run::run`), and the page of the session stays
  open (`end_in_app`). For pages, `edge` and `chrome` it is the end of the job as before. A part of a title is not enough: "Calculator" can be a mail
  "Calculator offer" when the app has closed. A whole part between dashes is (`is_named`). A window that was open before the `--start` of the same run stays.
- `--size` (`size.rs`) changes the window by `SetWindowPos` and `SetWindowPlacement`, never as the active one. Windows activates
  a window that it maximizes, so it is out of use (`EnableWindow`) for that moment. By way of minimized, Edge took the front from a user who typed,
  each time after a step had made its page active, and Calculator now and then (measured in Windows 11). A window of Chromium that comes up from minimized
  takes the front whatever the way (`ShowWindow`, `SetWindowPlacement`, out of use or not), and Calculator did when it had been
  maximized before, so `--size` minimizes neither browsers nor apps from the Store,
  and a run with it fails for a minimized browser (`get_ready`). Every other run on a minimized window of Chromium fails there too,
  except one that begins with `--front`: the user wants to see that window. When it came up for the run, Edge and Chrome took the
  front at the first time, also when they had heard that they are not active, and an Electron app 12 of 12 times. A user who typed
  lost most of the letters. The window goes to the back each time: larger, it would lie over a window of the user. One that always
  lies above the others would cover them, so it is only minimized. The numbers are those of `GetWindowRect`, with the frame that
  nobody sees around a window. What the output says is read from Windows afterwards: a program can limit its size, and that is said.
  When nothing has changed, the step fails. A program can give itself another size when it comes to a screen with another scaling,
  so the size is then set once more. A fixed size, a missing button, a dialog that holds the window, and a place or a size after
  which no 100 pixels of the title bar are on a screen fail before anything changes. So does a window that the user has in front,
  also when they are away.
- The side screen would give a window another size. So `--size` takes it back to its own place first, and it does not go there again until
  `--done` in the runs of that session (`SIZED` in `desk.rs`); then nothing is left to put back. One that the user has minimized on the side
  screen gets its old place back too. After `minimize` it may, as each minimized window. The window of a job in `edge` or
  `chrome` is still the one of the job then (`of_job`), unless the user had moved it before. A page in Offhandy's own Chrome takes the same
  way and not DevTools, where `Browser.setWindowBounds` has other pixels and makes a maximized window the active one.

### Where a job stands
The setting `where` and `--where` for one job (`Where` in `args.rs`, `screen_for` in `split.rs`). `--where` counts for the session until `--done`, or until 10 minutes after its last run.
- `auto` is the side screen, and `background` is what a PC with one screen always had: no window moves, and new ones open behind the others.
- `front` also brings an app up from minimized, and with one screen it splits the main screen. The front and the keyboard stay with the user in all three. A minimized browser is still refused, because it takes the front.
- While the setting is not chosen, the first call of a conversation that could move a window does nothing and returns `ASK` (`asks_where` in `run.rs`). The second one goes on as `auto`, so a job without a user never hangs. The question comes from the engine and not from the text of the tool, because a client reads that text once and would go on asking after the answer.
- A window that a page opens by itself follows the run that began last (`LAST`), because nobody knows its run.

### Split a screen
`src/engine/split.rs`. A window of a job stands beside the windows of the user on the side screen, not over them.
- `make_room` looks before a new page, a new window in `edge` or `chrome`, or an app goes there. When its usual place, 2/3 of the width, would
  cover no window that the user sees, nothing changes. Else the job gets the right part in full height: 1024 pixels times the scale of the screen,
  at least half, at most 2/3. Below about 1024 many sites change to their layout for a tablet.
- The windows that would be covered go to the left part. Those that stand there already share it with them, else one of the user would cover
  another one. Two or three stand one above the other, and the covered ones go first. All others stay.
- A window counts when it has a title bar, belongs to no job, is not always on top, and shows at 5 of 49 points. One of a fixed size only moves,
  and only when it fits. When one fills the whole screen without being a maximized window with a title bar, as a film or a page after F11, nothing can share the
  screen, and the job goes behind. The window for `--sign-in` does not make the others move.
- The user can type on in a window that moves. It gets no activation, and goes back behind the window that was above it. Windows activates a
  window that it maximizes. `EnableWindow` stops that (see `--size`), but takes the keyboard from the window that has it. The one in front is
  active already, so it is maximized without that (`give_place` in `desk.rs`).
- Nothing moves a window that hangs, that has more rights, in which an action of a job runs, or in which the user holds a button of the mouse.
- `tidy` runs after each call, every second, and before the engine ends. It asks the windows themselves: when none of a job stands in the right
  part any more, because it has closed, gone back, or the user has moved or minimized it, those of the user go back, also to maximized. One
  that stands elsewhere than it was put (50 pixels) or is minimized or maximized is forgotten: the user wants it so. One that cannot go back
  now gets its turn in a later call.
- A screen is split once. More windows of jobs use the same right part, and the small windows of a page open there. `Room` keeps the split while a window is on its way.
- A window of the user can come over the right part of a screen that is split already. `--front` then makes room once more, by the same rules
  (`give_way`): a window that hides those on the left gets the whole left part, and one beside them shares it with them. One that moves for the
  second time goes back to where it was before the first. `make_room` does not do that yet: the window of a second job covers such a window.
- `SPLITS` is locked only to read or to note something, never while a window is asked or moved, and no other lock is taken meanwhile.

### Start an app or open a file
- `--start` (`start.rs`) finds the app in `shell:AppsFolder`, and its open windows by the id that they give the taskbar, or by its program. Explorer
  opens it (`IShellDispatch2::ShellExecute`), as after a click of the user, with `SW_SHOWNOACTIVATE`. Measured in Windows 11 with three apps from
  the Store and a classic one, while the user typed and while they did nothing, in a program and in File Explorer: none came to the front, and no
  letter was lost. Started by a child of the program in front, as the engine can be one, the classic one took the front: it inherits that right.
- From the desktop Windows lets every new window take the front. So an app starts there only after 10 s without a key or the mouse, and the watcher
  notes that the window has taken the front by itself (`TOOK`): until the user touches something, it does not count as the place where they work.
- An app that wants more rights in its manifest (`wants_more_rights`) does not start: Windows asks the user about it, over their whole screen. So it is when its link has
  "Run as administrator" (`link_wants_more_rights`). It does start where Windows does not ask: a few of its own programs get the rights without it
  (`autoElevate`), unless Windows is set to always ask, and an administrator can have switched the question off.
- Its name (`Known::fits`): first a whole name, in the language of the user or in English, then a part of one. The English
  names come from what no translation changes: the id of the package ("Microsoft.WindowsCalculator"), the program, and the file of the link in the
  Start menu. The ids of a few apps of Windows say something else ("Microsoft.ScreenSketch" is the Snipping Tool): `OTHER_NAMES` has them. The
  words of an id count only for Microsoft, because "Example.Desktop" would else be "Desktop". A program that gets arguments gives no name:
  msiexec stands behind many entries. Apps that fit equally well are named, and none starts.
- It refuses a program for a console too, and takes no command line.
- With a path (`path.rs`), `--start` finds out what Windows would open, and then the same checks follow as for an entry of the Start menu. The checks
  look at the real name of the file (`canonicalize`): a short name such as `KEEPAS~1.EXE` or a point at the end would hide it. Of a link they take what it
  leads to, and Explorer opens that and not the link: a link can say more than it shows. So one with arguments is refused. Before anything touches a
  file, `on_server` reads the links of the file system on the way to it one by one, because Windows would sign the user in at the server behind one. A drive letter for a server
  is fine: the user has signed in there. `AssocQueryStringW` tells which program opens a document, with the verb "open", as `ShellExecute` gets it. What Explorer opens itself is refused, except
  folders: it can be a disk or a search on a server.
- The window of a file is one whose title names it (`names`), of the program that opens it or of one in the same folder: LibreOffice has its windows in
  `soffice.bin`. For a folder Explorer itself tells what each window shows. A new window without the name counts after 3 s, when it answers, and the output says that the
  title does not name the file. A program that had no new window and shows the name nowhere fails after 60 s: nothing proves that it took the file.
- An app with a large project can need half a minute and show a picture without a frame first. A window without a caption counts only after 5 s, and one that has not even
  the bits for a system menu, a button to minimize it or a border to size it only at the end of the 60 s.

## The user's own browsers: `edge` and `chrome`
`src/engine/app/browsers.rs`, for sites that need the user's sign-ins (some refuse a sign-in in an automated Chrome). Both follow the same code
and rules (`BROWSERS`), and so has Brave. One window per session and browser; the steps in it are those of any app. A small window without tabs that comes
right after an action of the job is of the page: the steps go on there until it closes, and it closes with the job. With the setting `browser`, `--open`
without a WINDOW works there too, and "page" is then that window. Vivaldi is not there: it draws its tabs and its address bar as a web page, so nobody
could tell the tabs of the user from that of the job. No extension, and nothing reads cookies or passwords. What stands here needs no DevTools and
no setting. When the user has switched on remote debugging, the steps go [another way](#beside-the-user-remote-debugging).
- `chrome.exe --new-window URL` gives the address to the running Chrome, which is found by its message window, whose title is the
  folder of the profile.
- When the browser does not run, the engine starts it. `--no-startup-window` first: the message window is there after 70 ms, and nothing of
  the last time opens. Then `--new-window URL`. With `SW_SHOWNOACTIVATE` at the start, no window of this Edge opens as the active one, for
  as long as it runs: also not one that the user opens then. A test profile ends 0.25 s after its last window has closed.
  Edge goes on without a window, but Chrome ends 0.3 to 1.4 s after such a start. When the address comes too late for it, the process that
  brings it is the browser, so that one starts in the same way, and the new window is looked for wherever the message window is then.
  After a crash the first window of Chrome is the active one all the same.
- Its parent is Explorer (`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`). A child of a packaged app gets the private AppData also without a package
  name (`GetCurrentPackageFullName` says none); a child of Explorer gets the real one.
- When the user has set it to go on where they left off (`session.restore_on_startup` in `Secure Preferences`, the only thing read there),
  the first window brings their old tabs back, whatever the switches. So with that setting and no window of it, the step fails. Brave has
  this setting from the start.
- A browser neither builds nor draws a page that other windows cover completely, as on a PC with one screen. Only while the previews of the
  taskbar are open does it draw all pages, and it knows these previews by the class of their window. `drawn.rs` sends their event for a window
  that nobody can see, for as long as a run works there. Nothing moves, and nothing gets the focus. `tests/real_tests.py` shows it.
- Chrome opens a window only as the active one of its process. Measured with Chrome 159: 90 to 110 ms after the start it shows and
  activates it, whatever the switches (`--app`, `--window-position`) or the show state of the start say, and it answers no message
  between making the window and showing it, so nothing can stop that. An Edge that the user started does it after 80 to 90 ms.
  While another program has the front, Windows keeps it there.
- So nothing opens and no address is typed while the front is in Chrome and the last input is less than 200 s old. It is looked at
  again when the window is there: if the user came to Chrome in these 100 ms, it closes at once. The one exception is the window of
  the job itself: when that is in front, the next address waits only until the user does not type or click, 10 s at most.
- The next `--open` types the address into the address bar of the window, which needs no new window. Chrome 159 is trying out a toolbar that is a
  web page of its own, with some profiles only (`--enable-features=InitialWebUI,WebUIReloadButton,WebUIToolbar` switches it on). Its bar shows an
  address that comes with the focus alone, but Enter then does nothing in most cases, so it gets a click first, and no key goes out before
  it has the focus. The rest of an address that Chrome adds can come a moment after the text, so Enter waits until the address has stood
  there alone for 0.15 s. `--enter` goes the way of `--open` in every address bar. That toolbar is also a second `Chrome_RenderWidgetHostHWND` in the window, and the
  page is the larger one. It is a second web document too, and while a page loads it can be the only one, so no document in it counts as the
  page (`Uia::page`).
- `--done` closes it after 45 s, `--close` at once. Without them the times of a page count (above): the hour when steps have
  clicked or typed there since the last `--open` (`used`), wherever the user goes meanwhile. Not one that the user has moved,
  has in front, has been in since the last run or has given a tab. In a tab that opens right after a step the job goes on. When the
  user has touched nothing since that step, the tab belongs to the job: it closes with the window, and the next `--open` goes on
  there. Else it can be theirs: the window stays open, and the next `--open` takes a new one. So it is too when the user has been in
  the window since the last `--open`, or had it in front then (`been`): they can have left a tab behind the page. After such a visit
  a window with more than one tab always stays, because a tab of the job can have closed, and the number is right again with a tab
  of theirs in it.
- "Leave site?" is a window that takes the focus in Chrome, and it asks for the front about 16 times a second (Edge: 6 times in
  all). So a window closes only when the user is not in Chrome, and else waits for that. The question is known by its form, because its words are
  in the language of the browser: a message box that belongs to the window. A question of the page itself does not belong to it, and the one
  about a running download is no message box. The first of its two buttons leaves. Brave has a question of its own before a window with more
  than one tab closes (`WindowClosingConfirmDialogView`), and there the first button closes them all. When the user has been in the window
  meanwhile, or a new tab is there, the second button keeps it open: a question that nobody answers would go on asking for the front.

### Beside the user: remote debugging
`src/engine/theirs.rs` and `src/engine/socket.rs`. All windows of a Chrome share one process and one keyboard focus, so messages to one of them disturb
the user in another. DevTools needs no focus. Chrome 144 and later, and Edge, have a switch for it, which only the user sets: `chrome://inspect/#remote-debugging`.
- While it is on, the browser listens on 127.0.0.1, and `DevToolsActivePort` in the folder of its profile has the port and the path. That file can be
  an old one. So the engine connects only when the process that listens there is the one with the message window of this profile.
- The browser asks the user at each connection, and answers only when they press Allow. So there is one connection for each browser, and all sessions share
  it. A session that comes while the question is open waits for the same answer, also when the caller of the first one has gone. The step waits 60 s for it,
  and never asks again by itself, so a failed connection ends `--every` too.
- Nothing in Offhandy presses that button or sets the switch, and the agent cannot do it by UI Automation: while the question of the engine is open, all that a step
  sends to that process is refused (`unasked` in `app/input.rs`), and so is every action on the page `inspect` of a browser. A question that another program
  has raised looks like any other window, and `hands` does not know this one either.
- `--open` and `--new` go this way whenever the browser takes connections, and the later runs go where the page of the session is (`there` in `run.rs`).
  From there on it is the engine of Offhandy's own Chrome, with all its steps. A session has a list of pages for each browser, and `Session::turn_to` puts
  the one of this run in place, so "page" and "chrome" never mix.
- `Target.setDiscoverTargets` reports all tabs of the user. `State::admit` keeps only the pages that a job has opened, and those that these have opened. Of all
  others it keeps nothing, not even a number. When the user is in the window of a page and has touched something since the last step in that page, a tab
  that opens from it is theirs: it is not used and not closed. A window in front that belongs to no job counts as that window when no window of the page is
  known to be open, because they can have moved the page there (`can_hold`). Not known: a second tab of a page that they have moved out while its first one
  stays.
- DevTools does not say which window of Windows a page has. A window counts as one of a job only when it is new since the last step and is the only new
  one with the size that the browser names. When that is not clear, the window belongs to nobody here, and nothing moves it. The windows are counted anew every
  200 ms while steps work, but not while one opens. A new one that nobody knows yet is never noted as the place of the user before a step.
- Windows lets the program in front give the front to another window of its own. When a window of a job gets it from a window of the user in the same browser,
  it goes back, unless they have clicked outside their window or used Alt or the Windows key (`went` in `watch.rs`). That they type tells nothing, because they
  type in the same program. Until then it has their keyboard: Chrome activates the window that a page opens, and nothing in DevTools stops that.
- "Leave site?" would take the keyboard too. So before the job loads another page or closes one, `leaves` sets a mark in page.js, and a listener that is there
  before those of the page keeps `beforeunload` from them. It counts once. When the user leaves the page, the page asks as always.
- In a window that is not the last active one, Chrome can answer `confirm()` and `prompt()` with Cancel by itself. DevTools tells only that the dialog has closed.
  When no step has answered it, the step fails (`canceled` in `steps.rs`), because the page has not done what the click was for.
- Chrome drops the first click or key before a page has drawn something. Offhandy's own Chrome has a switch against that, the user's has not, so the first
  input into a new page waits for its first picture, 3 s at most (`drawn` in `page.rs`).
- A download goes where the user's browser saves all files. The engine changes no setting for that, and names the file when the browser does.
- Nothing here can end the browser: the engine has no handle of its process, and `Chrome::close` returns at once. It only closes the connection, 10 minutes after the last
  page of a job has gone, and when the engine ends. When the connection breaks, its pages are forgotten, and stay open for the user:
  `--close` and `--done` say so. A run that works elsewhere does not start the 10 minutes anew.

## The front window
### Give it back
Windows keeps a program from taking the front only while the user works in another one, and never from the desktop. If the user only watches
a film, Chrome could take it when a page opens a window, and an app when a step opens one. When a window of Offhandy's Chrome gets
the front, or one of the app of a run from an action until 3 s after it has ended (60 s for an app that `--start` opens), and the
user's last input is older than 500 ms, the window that had the front before gets it again, if it is still there and not minimized.
An action ends when its call comes back from the program: that can be long after the step, but it counts for 25 s at most.
SetForegroundWindow comes first, but Windows 11 mostly refuses it to the engine: there the ForegroundLockTimeout is 2147483647 ms
while Windows runs, whatever the registry says. The window in front may pass the front on, so it gets `SC_HOTKEY`, a command of
Windows for that, with the window of the user. Measured in Edge, Chrome and an app from the Store: 5 to 25 ms later the front is
back.

Two things follow from that. A window that passes the front on loses its focus with it, and drops the next key: Edge took an address and
never opened it. So before it activates a window, a step waits until that is over (`watch::passes_on`), and after it has set the focus it
does both again. And an app from the Store has the front before Windows shows it. If Settings loses the front in that time, it stays hidden,
Windows puts it to sleep, and its window does not answer any more: 4 of 5 starts ended so. So the front goes back as soon as the window shows,
about 15 ms later.

Calculator and Clock show only after 0.4 s. Their content is a window of another program that comes into the frame between 0.35 and 0.7 s. From
then on `SC_HOTKEY` does nothing in the frame: 0 of 9 times the front came back, and 4 of 4 times before that. So after 0.15 s it goes back in any
case (`HIDDEN`). These two then show all the same.

When Windows wakes an app that it has put to sleep, the app takes the front and shows 0.2 s later, but no event tells of the front.
`EVENT_OBJECT_UNCLOAKED` comes when the window shows, so the watcher listens for that too (`woke`).

Windows does not tell all. A dialog for files takes the front once more about 50 ms after it has lost it, and mostly no event tells of the
second time: with the user away it stayed in front in 6 of 8 tries. And the event for the front comes a moment before `GetForegroundWindow` tells
the same, also for a window that Windows then keeps from the front. The watcher waits up to 50 ms for that, but on a busy PC a window can come
later. So for 3 s after such an event the watcher looks itself every 20 ms whether this window has the front (`look_again`), and for no other
one. Whether a late window is the place of the user is decided at its event: they had touched something in the 500 ms before, or it was not of a
job. Any other one goes back, but only until the user touches something, because from then on it can be theirs. On a PC so busy that the event
itself comes more than 500 ms after the click of the user, the window goes back too, and they have to click again.

It never fires when the user went to that window themselves, or was in the same program before: a dialog that a click in the front app opens
keeps the front. What they click can need longer than 500 ms, as a link in a mail that opens in the app of the job: for another window of
that app each input since the first of the actions counts, because while the user works, Windows lets no program take the front by itself.
In Offhandy's Chrome each input since the first of the steps counts, up to 10 s back: a page can open a window long after them. From the
desktop Windows lets each one, so there it stays at 500 ms. The desktop has the process of File Explorer, but here it is no window of it.

Some programs press a key themselves, because Windows then lets them take the front also from a user who types, and `GetLastInputInfo`
counts that as the user. Such a key comes from no device, which raw input tells (`key`): it is a copy, so it cannot hold up a key of the
user as a hook could, and which key it was is not read. When one came in that time and no mouse button is down, it was not the user, and
they count as away for as long as before the action (`win::not_theirs`), else the next steps in that app would be refused. The same when the
app had the front already and so no event comes, but only for the first key after an action and when the user was away for 2 minutes before
it: more keys can come from the remote control of a user who is back. In both cases they count as back from the moment at which a key of a
device came, a mouse button was down or the mouse stood elsewhere than at the action (`note_back`). Only a click between two looks that
moves nothing stays unseen.

While `hands` has the PC, it brings the windows to the front, so nothing is given back. In the user's own browsers only the window of the
job and new ones count (`edge`, `chrome`), so there they also get it back when they left another window of that browser in front.

A window that is busy gets `SC_HOTKEY` when it answers again, but after 2 s only if the user has touched nothing since: they can have come
to it. One watcher does it for Chrome and all apps, so that it knows one front window. The engine changes no setting of Windows for this.

### Bring a window there: `--front`
`--front` (`front.rs`, `watch::bring`) is for "open ..." and "show me ...". It waits until the user has touched nothing for 1 s. A move of the mouse counts too: a
click can follow it, and it would hit the new window. While `SHQueryUserNotificationState` tells of a full screen, the step fails. The window is
noted as the place of the user (`FRONT`) before it comes, so the watcher does not take it back. If Windows does not let it come, the old place is noted again, and
the step says so.

When the window would cover the one in front, on any screen, the two [share that screen](#split-a-screen) first, also when it is split already. A window
that `--front` has brought counts as one of a job while it stands only in the right part, so the next one comes over it. When the user has made it larger, it
makes room like their others. The split ends when the user closes, minimizes or moves the window that came. If it still stands there when the engine ends, both stay as they are. A window to which `--size` has given a size
in this session keeps that. To make room can take a moment, so a key that the user has pressed meanwhile keeps the window from the front.

## The real mouse and keyboard: `hands`
For apps that name no controls, and only in `src/hands/`. It takes the PC from the user, so:
- It works only when there is a file `hands` in `.offhandy` in the folder of the user. `OFFHANDY_HOME` does not count for it: whoever starts Offhandy
  can set that, also Claude.
- A step with the mouse or the keyboard starts when the user has left the PC alone for 3 s (`--look`, `--list` and `--wait` do not wait) and holds no mouse button and no key for shortcuts. A button that a program has left down
  would turn each click into something else.
- The user wins. Every event of Offhandy has a mark, and hooks for the mouse and the keyboard see each event without it, also one of a screen
  keyboard or of remote control. The first one ends the steps, and what Offhandy holds down goes up. Less than 4 pixels are no touch: a bumped
  table is no wish. Esc does not reach the app. When Windows sets no hooks, no step is done. After a panic the program ends without cleaning up,
  so a hook for that lets go of the mouse button or the keys first. When somebody ends the process while it drags, the button stays down.
- A finger or a pen gets to no hook when the program under it handles touches itself, as every browser does. So the thread of the hooks also gets
  the raw input of touch screens and pens.
- A drag that ends on its way gets an Esc before the button goes up when a file or the like is dragged, because the release would drop it there.
  Not while Ctrl or Alt is down: with them Esc opens the Start menu or another window, so what was dragged can land in a wrong place.
  For any other drag Esc could close a window, so there the error says that the button was let go.
- As long as it works, or keeps them for the next call, the engine closes no finished page and moves no window of an app back: "Leave site?" would
  come to the front.
- A frame around every screen shows that Offhandy has the mouse and the keyboard. Clicks go through it, and pictures do not have it.
- A click at a place of the last picture goes there only when the same window still stands there and the screen around it still looks the same.
  Keys go only to the window that Claude has seen in front, or to one of the program that the last step worked in: a chat that comes to the
  front gets nothing. Windows draws the frames of all apps of the Store in one program, so the app inside the frame counts.
- `--app` takes an open window whose title or program has exactly this name, then the app of the Start menu with this name, in the same way as for
  `--start`: its open window, or a new one that belongs to the started program or has its name. Only when no app has the name, a window counts that
  has it as a whole part of its title: any page can put "Calculator" there. The mail "Calculator offer" never counts, so that the next steps cannot
  type into it. When only another one has come after 5 s, the step fails and names it. A program for a console is not started at all, because a terminal opens for it.
- A key after a click on anything but a field waits up to 0.9 s after the click for a question of the program: an Enter before it would press the
  button once more.
- Nothing goes to the windows of `src/refuse.rs`. Fields for passwords and pages for signing in get no text and no key except Tab and Esc, which
  write nothing there, but a click is possible. A refused window can also be a part of the window of another program, as a terminal in an
  editor. When a window does not tell what has the keyboard, no key is sent. Typing never uses the
  clipboard, but the keys ctrl+c and ctrl+x of `--key` replace what the user has copied.
- The address bar of File Explorer runs what stands there, as the box "Run" does. So only the whole path of a folder goes into it, and Enter is
  refused while anything else stands there. `--key` writes no letter into it and pastes nothing,
  and `hands` clicks nothing in the list below it: a click on a file there runs it.
- A path on a server with a whole internet name or a public address is refused before anything looks there, also for an upload, and in a
  dialog for files when one step has the whole path: Windows can send such a server the proof with which the user signs in. `\\nas\photos` and a drive letter work.
- A picture is given only when it shows nothing of a password manager that it knows by its program. The look for one comes before the picture, because one can close right after
  it, and again after it, because the step before can have opened one. It finds each part that is 8 pixels wide and high (12 on a screen with 150 %):
  one that is half on the next screen, or a strip beside another window.
  The Task View, the list of windows and the previews of the taskbar show small pictures of all
  windows, so while one of them is open, any open password manager is enough for a refusal, also a minimized one.
- No fixed waits: after an action the next step looks at the screen until it has changed and then stood still for 200 ms, or for 300 ms when
  nothing changes (50 and 100 ms after letters), at most 1.5 s. The last shades of a color that fades are no change:
  after a click they took 0.6 s and showed nothing new.
- Text goes out letter by letter, each when the program has taken the one before. The rich edit field of Notepad lost
  letters or showed one of them 10 times when they came while it drew one. So each letter for such a field waits until it shows the one before,
  and 30 ms longer after a space or a punctuation mark: the field works on the word before it then. No letter ever goes there again. One that
  the field does not show in 3 s can be late, and with a second one it would stand there twice, so the step ends there. The hook drops a letter
  when another window has come to the front. A step that ends in the middle says how many letters or keys went out. The field is read afterwards.
- `--done`, or 45 s without a call, gives the front window and the cursor back. So does the end of the caller in the middle of the steps: the user
  has stopped the command, or a client has canceled the call of the MCP server.
- Its tests take the mouse and the keyboard for minutes, so they run only in a virtual machine: `tests/hands_tests.py`.

## The list of faults
`src/engine/faults.rs`: `faults.md`, Markdown with the parts Open and Fixed. A line is `- #7 fault | example.com | what |
DESK LAPTOP | 3x, last 4.2 s | 2026-01-30 to 2026-02-01`, and in Fixed also the date, the commit and what changed.
- It lies in the home folder, or where the one line in `faults.path` there says: the full path of an `.md` file, for example on a share, so that
  several PCs have one list. `offhandy config` does not show this file, because hardly anybody needs it.
- An entry goes to `faults.waiting.md` in the home folder first, before the answer of the run, and from there to the list after it, so a PC that is
  off (Windows waits 20 s or more for it) holds up nobody, and after a try without an answer the next 60 s are left out. The
  engine does not end before the entry is in one of the two (`Busy`). `--faults` and `--fixed` wait 10 s at most, and
  3 s when that PC does not answer at all.
- Two writers: (`src/engine/store.rs`) `faults.lock` is open without sharing while one reads, changes and replaces the list, and so are `notes.lock` and `places.lock` for the notes and the places. That
  works over a share, and Windows ends it together with the program. The new text goes to a file of its own that then takes the place of the
  old one, so nobody ever sees a half list. Lines of a person stay.
- A damaged file never stops a job: a bad byte, a file of zeros after a power cut, more than 4 MB, or a lost heading. What can be read goes on, and the old
  file lies beside it as `notes.damaged.md`. Only a list behind `faults.path` without the two headings stays as it is, because it can be a file of the user.
  When a note or a fault cannot be saved, the run says so and goes on.
- Notes stand under a heading for each app or site, with the day on which each was saved. The oldest go when an app has more than one run shows (6000
  letters), and with more than 300 apps the one that nobody has used for the longest time. Places follow the same rules (20,000 bytes, about 60 of them).
- The steps that worked in an app (`src/engine/app/worked.rs`) go to `notes.md` without a call of the agent, because hardly any agent saves a note. Each
  step that went through is kept in the session, with the control that it really used, and the calls are counted, also those that failed. At the end
  of the job (`--done`, `--close`, or 10 minutes without a run) they become the line `- worked: STEPS (7 calls, 2026-12-29)`. After
  45 s it can be only a pause, such as a question to the user, and half a job must not be kept. There is no line when the last run
  that did something failed, also when a look after it went well, nor when a run with `--every` was a part of the job. A thread of
  its own writes it, so no answer waits for it. Only `is_app` in `app/mod.rs` decides that websites are left out: by the name of the
  browser, and in a window with the engine of Chrome also by the address of its page. So an app that shows its own website in such a
  window is left out too.
- As little as possible that is private may stand in that line. Only the kinds in `KEPT` keep their name, and only when it does not look like a file, an
  address, a number with four or more digits, a sentence or a key of a number pad (`may_stay`). Calculator calls such a key "Five", and others
  "Digit 5", so a button that shows only a digit, perhaps with the letters of a phone, or has one behind a word counts as one too (`shows_number`).
  A row is `<ListItem>`, a value `VALUE`, a place in a picture `<Place>`. The name of a button can still be a person or a short text. A click that
  only shows a menu is left out, and so is a `--wait`: its text can be a value.
- Two lines are the same job when their first and their last step are the same and they share 60 % of the names of their controls. The one with fewer calls
  stays, an old one only when this job has used all its controls too: the app can have changed. An app has four such lines at most. They go before
  any note of an agent, and no line of a person goes for them. `--note "worked:"` deletes them.
- The same open entry (kind, topic, what) counts up. One that is fixed and comes back is a new one with `was #7`.
- Privacy: `kind_of` turns the text of an error into words of its own table, so no part of a page or of a value can come through. The
  name of a control is not there: it is a text of the page. No address beyond the site.
- Later sessions read the faults and the notes (`notes.md`), so a page must not speak through them: the output calls them data, each line
  stands behind "> ", and a note has at most 600 letters. An address with http:// or www., one with a path, and a mail address become the word
  ADDRESS. A name such as example.com stays, because it can be the name of a file.
- Not there: a wrong command line, a wait without its text, a text after `!`, and what is refused on purpose. A step counts as slow
  from the moment on that it has found its control: before that, waiting is its job.

## Live view
`src/view/` reads one JSON message per line from stdin and ends when stdin closes. A process of its own, so that it can never hold up a step. Its
windows are transparent for the mouse, never take the focus and stay out of screenshots (`OFFHANDY_VIEW_CAPTURE=1` puts them in).
All of it looks like the logo, a linocut: ink on cream, no other color but the red of a step that failed, and corners as a knife cuts them.
`node scripts/hand.mjs` draws the hand with its cursor for the live view, the logo, the banner and the bar in Claude Code.
At work the hand opens, and the second cursor is the one that it held. It goes back into the hand at the end. Its fingers do nothing else.
An app has one hand: a menu or a dialog belongs to the job of its main window (`home` in `src/view/mod.rs`), also when it has closed already.
The card with the steps is off (setting `steps`): most users want to see where the agent works, and not each step.

In Claude Code the plugin also shows the steps (`hooks/`, a mod): one bar above the prompt for all calls after a prompt, which opens to the steps. The calls in
the chat stay as Claude Code draws them. The next prompt of the user takes the bar away. A failed call is red and says why only when the turn ends with it
(`turn.complete`): most failures tell the agent to look again, and the next call works. Else its step is a grey line with a cross. The mod reads the
steps from the call itself. For the state of each one it makes the file `live/SESSION.json` in the home folder and takes it away after the call.
The engine writes there only when that file exists (`tell_chat`), so nobody else has the file or the work. `claude plugin test .` runs `tests/chat`.

## Code
Few dependencies: `serde_json`, `windows` and `windows-sys`; no async runtime, no browser library, and no network traffic of its own. Plain
functions, short comments that say why. The name of the product stands in `src/name.rs`. The steps of a website are in `src/engine/steps.rs` and the
files of `src/engine/steps/`, those of an app in `src/engine/app/steps.rs`, the files of `src/engine/app/steps/`, and one file for each larger step.

## Build and tests
- `scripts/build.ps1` builds `target\release\offhandy.exe` without the folders of the PC in it. `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings` and `cargo test` must pass.
- The tests need a program that takes their orders (`TEST_HOOKS`), and say so when it does not: one of `cargo build`, or a release build of
  `scripts/build.ps1 --features test-hooks`. The program for users has no hooks; `offhandy --version` tells the two apart.
- `python tests/all.py` runs all suites: `web_tests.py` (pages of `tests/web`), `app_tests.py` (windows of apps, the user's browsers with test profiles, and the main rule there), `mcp_tests.py` (the MCP
  server, `--as` and `doctor`), and the live view: `view_move.py` (alone), `view_check.py` (with pages, waits and an app), `view_cover.py` (the user
  covers the page), `view_log.py` (the messages of the engine). The first three also take names of cases.
- All these run with `--hidden`, on a Windows desktop that no monitor shows: nothing may appear on the user's screen, and no test uses their
  browsers, their profiles or their home folder. The tests need Chrome and Edge. Two runs at the same time need a folder each:
  `OFFHANDY_TEST_FOLDER`.
- Two tests need a real screen, so they run only on a test machine that nobody uses: `tests/real_tests.py --real OFFHANDY.EXE` and
  `tests/hands_tests.py --real OFFHANDY.EXE`.
