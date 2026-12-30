import { expect, test } from 'claude-code/testing'

import { callsOf, failureOf, windowOf } from '../../hooks/calls'

const bash = (command: string) => callsOf('Bash', { command })

test('a command becomes steps in plain words', () => {
  expect(bash('offhandy "Calculator" --click "Seven" --wait "Display is 7|!error" 10 --look --done')).toEqual([
    { where: 'Calculator', steps: ['Click Seven', 'Wait for Display is 7', 'Take a picture'], name: '' },
  ])
  expect(bash(`cd /tmp && ~/.offhandy/bin/offhandy.exe --as two --start 'C:\\Notes\\my list.txt' --front 2>&1 | tail -5`)).toEqual([
    { where: 'my list', steps: ['Start my list.txt', 'Bring the window to the front'], name: 'two' },
  ])
  expect(bash('offhandy page --set "Due > date" "a \\"b\\"" --list')[0]!.steps).toEqual(['Set Due > date → a "b"', 'Read the controls'])
  expect(bash('offhandy --open https://example.com/orders/new?id=7 --list')[0]).toEqual({
    where: 'example.com', steps: ['Open example.com/orders/new', 'Read the controls'], name: '',
  })
  expect(bash('offhandy "Notepad" --where background --click Save')[0]!.steps).toEqual(['Click Save'])
  expect(bash('offhandy')[0]!.steps).toEqual(['Look which windows are open'])
})

test('PowerShell and the MCP tool', () => {
  const command = `Start-Sleep 1; & "$env:USERPROFILE\\.offhandy\\bin\\offhandy.exe" 'Notepad' --set 'It''s on' on`
  expect(callsOf('PowerShell', { command })).toEqual([{ where: 'Notepad', steps: ["Set It's on → on"], name: '' }])
  expect(callsOf('mcp__plugin_offhandy_offhandy__offhandy', { args: ['page', '--click=Save'] })[0]!.steps).toEqual(['Click Save'])
})

test('two tries count once, and other commands not at all', () => {
  expect(bash('offhandy "Notepad" --list Save || ~/.offhandy/bin/offhandy.exe "Notepad" --list Save').length).toBe(1)
  expect(bash('NAME=x offhandy "Notepad" --look')[0]!.where).toBe('Notepad')
  for (const command of ['R=somebody/offhandy; gh repo view $R', 'offhandy --help | grep x', 'offhandy config order', 'offhandy doctor', 'git log -- offhandy', 'ls ~/.offhandy', "cat <<'E'\noffhandy page --click Save\nE"]) {
    expect(bash(command)).toEqual([])
  }
  expect(callsOf('Read', { file_path: 'offhandy' })).toEqual([])
})

test('the output', () => {
  const text = 'clicked Seven\nFAILED: the user is typing\n2 steps in 1.5 s\npicture of the window: C:\\p\\a b.jpg (--click "X,Y" clicks at a place in it; it is 640 x 480)'
  expect(failureOf(text)).toBe('FAILED: the user is typing')
  expect(windowOf('started "Notes" behind the windows of the user. WINDOW for later runs: "Letter - Notes"')).toBe('Letter - Notes')
})
