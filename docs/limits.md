# Known limits

The [README](../README.md#faq) answers the questions that most people have. This page is for the rest.

We test Offhandy on Windows 11. On Windows 10 we have only tried the installation, one website and the Calculator.

## Apps

- Resting the mouse on something works in the background only in Offhandy's own browser. Dragging works there and in many apps, but not for files, rows, texts, buttons, checkboxes and links of an app, not at a title bar or a scroll bar, and not from one window to another. It does not work in apps made with WPF or made like a browser. For the rest, and in your own Edge, Chrome or Brave, both need [`hands`](#hands-the-real-mouse-and-keyboard).
- A double click in an app made with WPF works only with [`hands`](#hands-the-real-mouse-and-keyboard).
- An app that presses a key itself to come to the front, as File Explorer can, keeps the front when you hold a mouse button in another window just then, as to draw or to select text.
- When an app presses a key itself just as you come back, Offhandy can miss a single click without any movement, and the next step can then work in the app that you are in. Move the mouse a little.
- In the app that you have in front, the agent clicks buttons, presses keys and types while you do not. It waits up to 10 seconds until you have not pressed a key for 3 seconds. It does not wait with checkboxes, radio buttons, list and tree entries, tabs, sliders and the value of a field without your text cursor, so a tab can change while you type. In Offhandy's own browser nothing waits. What it clicks there can take the text cursor, as a click of yours does. Is another window of the same app in front? Then most steps there fail until you leave the app or do not touch the PC for 2 minutes (200 seconds for a window that it has opened in your own Edge, Chrome or Brave).
- When you click into a text that the agent types just then, or move its cursor with the arrow keys, the rest of the text goes to that place.
- A very long list can take too long to look through. Then the step can fail or miss a second row with the same text, and the output says so. The whole name of a row is safer than a part of it.
- Offhandy does not work in a minimized window of Chrome, Edge, Brave or an app that is made like a browser, as many chat apps are: it would come up in front of you. Open the window. It can stay behind your others.
- `--start` with a file knows by the title of a window that the file is open. A file of the same name in another folder can have the same title. When you use the keyboard or the mouse without a pause, `--front` gives up after 10 s.
- In LibreOffice, typing into cells works in the background, but shortcuts and menus do not, and a field in a dialog can show the text of `--set` while LibreOffice works with the old one. So a job there takes many steps.
- In an app that draws everything itself, Offhandy finds a text only when the text recognition of Windows reads it right. That can fail for one word, as "Expolt" for "Export", and for a script whose words stand without spaces. It needs an installed language of Windows that has it. Some of these apps open a menu for a click in the background, but then ignore the click on its entry, because they ask Windows for the real mouse. In others, such as Audacity 4, a submenu opens only when the real mouse rests on its name. Then only a function key that does the same helps, or `hands`. Shortcuts with Ctrl, Alt or Shift that no menu names do not work: a message cannot carry them. The user's own browsers and, for clicks, apps made with WPF are left out.
- A place that the agent gave a name counts only while the app looks the same there. After another theme, another scale or a new version, the agent needs a picture again. Offhandy cannot tell two things that look the same at the same place, such as the bin beside each row of a list. The agent is told never to name those.
- Some apps hear Enter only as a letter, not as a key. When such an app also changes something by itself, such as a clock, Offhandy can take that for the answer to Enter. Then it says that it pressed Enter, but nothing has happened.
- Offhandy reads a notification while it is on the screen. Only you press its buttons. It does not read those that lie in the notification center already.
- With two or more screens, Offhandy moves an app window that is mostly covered or minimized to your leftmost side screen while the agent works in it. The window goes back when the job is done, or 45 seconds after the last call. No setting turns this off.
- When a window of the agent would cover yours on that screen, yours get smaller and stand in its left part, up to three of them. `--front` does the same with the window in front of you, on any screen. They get their old place and size back when no window of the agent stands beside them any more, except those that you have moved or changed meanwhile. If the engine of Offhandy crashes, they stay as they are. A window that hangs, has more rights than Offhandy, or has no title bar of Windows stays where it is and can be covered. So does one with a fixed size when it is too large for the left part. One that cannot get narrow enough lies partly under or over the other one. While a film, a game or a browser with F11 fills the side screen, the agent works behind your windows.

## The clipboard

- Cut, Copy and Paste in the menu of an app use your clipboard, and so does a Copy button on a website or in an app. When the agent uses Cut or Copy, what you had copied is gone. The output reminds the agent to tell you, but only when it is sure that what is gone was yours. It is not sure when you may have copied something new in that app yourself, or when what you had copied came from that same app. Paste puts it into the app, where the agent can read it.
- `--clipboard` shows the agent what you have copied, or puts a text there. The agent is told to use it only when you ask for it. Offhandy does not show it when a password manager has marked the content as secret.

## Browsers

- When a page moves to a password field by itself while Offhandy types, some letters can get in there. [SECURITY.md](../SECURITY.md#what-the-program-enforces) says when and how many.
- Some buttons on websites are drawn anew when they are pressed. Then a step can say that it failed although the click worked. The agent is told to look at the page before it tries again.
- In your own Edge, Chrome or Brave, and in apps that are made like a browser, a click with the mouse goes to a place. When the page moves in the last 0.03 seconds before it, the click can hit something else, and Offhandy still says that it clicked. That is so for `--tap`, `--double`, `--right` (only in such apps), and `--click` on a text or on what opens something, such as a menu button, a drop-down field or "Show more". It is also so for `--click` on a list entry, a tab or a radio button that reacts only to the mouse, and for `--set` on a drop-down that takes only the mouse. `--click` on any other button or on a link does not have this fault.
- When you open a window of Offhandy's own browser from the taskbar, it can go behind your other windows on a slow PC. Click it in the taskbar once more.
- When Offhandy's own browser is Brave and you close its window, the page can come back as a second tab if the agent opens another one in the same second. Close that tab, or Brave stays open.
- In your own Edge, Chrome or Brave it can work behind other windows only because of a behavior of these browsers that is not documented. An update of them can end that.
- With [remote debugging](../SECURITY.md#your-own-edge-chrome-and-brave) switched on in your own Edge, Chrome or Brave, the steps there work as in Offhandy's own browser, also while you use that browser, and what this page says about your own browsers does not count. Five things are different. The browser asks you to allow each new connection. A download goes where your browser saves all files, and if it asks you for the place, that question comes to you. When you open a window yourself in the same moment and with the same size as one of a job, Offhandy does not know which is which, so the one of the job can stay where it opened. When a page of a job opens a small window while you type in that browser, the browser gives it the keyboard until Offhandy gives it back, so a letter that you type in that moment can go there. And the browser can answer a question of a page (OK or Cancel) with Cancel by itself, because the window of the job is not the one that you use. Then the step fails and says so.
- When your own browser is set to go on where you left off, as Brave is from the start, the agent can use it only while it is open: else your old tabs would open too. The agent asks you to open it then.
- `--save` makes a PDF or a picture of a whole page. It never writes over a file that is there.
- Two copies of Offhandy, such as the plugin and the one from the script, share one browser profile. Only one of them can have websites open at a time. The other one can go on when the first has closed its pages.

## `hands`: the real mouse and keyboard

For apps in which nothing else works there is `offhandy hands`. It uses your real mouse and keyboard, so you cannot use the PC meanwhile. It stops when you touch the mouse, the keyboard or the screen.

It is off until you make an empty file named `hands` (not `hands.txt`) in the folder `.offhandy` in your user folder. This does it in PowerShell:

```powershell
New-Item -Force "$env:USERPROFILE\.offhandy\hands"
```

To switch it off again, delete the file. When you stop `hands` with Ctrl or Alt while it drags a file, the file can land in a wrong place. The output says so.
