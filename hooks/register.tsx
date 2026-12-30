import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register } from 'claude-code'

import type { OffhandyRun, OffhandyStep } from '../types'
import { asksOf, callsOf, failureOf, textOf, windowOf } from './calls'
import { RESTS, WORKS } from './hand'

/** The calls after the last prompt, and those from before that still run. */
const runs = atom({ plugin: 'offhandy', key: 'runs' } as const, [])
const isOpen = atom({ plugin: 'offhandy', key: 'isOpen' } as const, false)
/** The turn is over. Before that a failure is no news for the user: the agent sees it and tries another way. */
const isOver = atom({ plugin: 'offhandy', key: 'isOver' } as const, false)

const LOOK = 250 // milliseconds between two looks at the running steps
const SHOWN = 12 // lines in the open bar: more would push the chat away

const MARK = { waits: '·', runs: '›', done: '✓', failed: '✗' } as const
const COLOR = { waits: 'inactive', runs: 'text', done: 'text', failed: 'error' } as const // no other colour than the red of a failure, as in the live view

/** The file in which the engine tells the state of each step while a call runs. It writes there only when the file exists. */
async function liveFile($: EngineInterface, name: string) {
  const home = (await $.env.get('OFFHANDY_HOME')) ?? `${await $.env.get('USERPROFILE')}/.offhandy`
  const session = [await $.session.id(), name.trim().toLowerCase()].filter(Boolean).join(' ')
  return `${home}/live/${session.replace(/[^\p{L}\p{N}-]/gu, '_')}.json`
}

/** What the bar says: the step of this moment, and at the end what was done where, or why the job ended with a failure. */
function summary(all: OffhandyRun[], last: OffhandyRun, isBad: boolean) {
  if (last.state === 'runs') {
    const step = last.steps.findLast(step => step.state === 'runs') ?? last.steps[0]
    return [last.where, step?.text].filter(Boolean).join(': ')
  }
  if (isBad) return last.failure ?? 'It did not work'
  const count = all.reduce((sum, run) => sum + run.steps.length, 0)
  const places = [...new Set(all.map(run => run.where).filter(Boolean))].join(', ')
  return `${count} ${count === 1 ? 'step' : 'steps'}${places && ` in ${places}`}`
}

type Line = { text: string; state?: OffhandyStep['state']; isBad?: boolean }

/** The lines of the open bar: the steps under the window in which they were done. Only the call that ended the job with a failure is red and says why. */
const linesOf = (all: OffhandyRun[], bad?: OffhandyRun) =>
  all.flatMap((run, i): Line[] => [
    ...(run.where && run.where !== all[i - 1]?.where ? [{ text: run.where }] : []),
    ...run.steps.map(step => ({ ...step, isBad: run === bad && step.state === 'failed' })),
    ...(run === bad && run.failure ? [{ text: run.failure, state: 'failed' as const, isBad: true }] : []),
  ])

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    await update($, runs, () => [])
    return next(e)
  })

  on('prompt.submit', async ($, e, next) => {
    // after a word of the user in the middle, or the end of an agent, the job goes on
    if (e.turnId === undefined && e.origin.kind !== 'task-notification') await update($, runs, all => (all ?? []).filter(run => run.state === 'runs'))
    return next(e)
  })

  on('turn.complete', async ($, e, next) => {
    await update($, isOver, () => true)
    return next(e)
  })

  on('tool.call', async ($, e, next) => {
    const calls = callsOf(String(e.tool), e)
    const id = e.tool_use_id
    if (calls.length === 0 || id === undefined) return next(e)

    const change = (to: (run: OffhandyRun) => OffhandyRun) => update($, runs, all => (all ?? []).map(run => (run.id === id ? to(run) : run)))
    const startedAt = await $.clock.now()
    const steps = calls.flatMap(call => call.steps).map((text): OffhandyStep => ({ text, state: 'waits' }))
    const run: OffhandyRun = { id, where: calls[0]!.where, steps, startedAt, seconds: 0, state: 'runs' }
    await update($, runs, all => [...(all ?? []), run])
    await update($, isOver, () => false)

    const file = await liveFile($, calls[0]!.name)
    await $.fs.write(file, '[]').catch(() => undefined)
    const look = async () => {
      const now = await $.clock.now()
      const news: OffhandyStep[] = await $.fs.read(file).then(JSON.parse).catch(() => [])
      await change(run => ({ ...run, seconds: (now - startedAt) / 1000, steps: news.length > 0 ? news : run.steps }))
    }
    const timer = $.clock.every(LOOK, () => void look())
    let failure: string | undefined = 'It was stopped'
    let where = run.where
    let asks = false
    try {
      const answer = await next(e)
      const text = answer.deny ?? answer.text ?? textOf(answer.result)
      where = windowOf(text) ?? where
      asks = asksOf(text)
      failure = failureOf(text) ?? (answer.deny !== undefined || answer.isError === true ? text.trim().split('\n').at(-1) : undefined)
      return answer
    } finally {
      timer.cancel()
      await look()
      await $.fs.remove(file).catch(() => undefined)
      if (asks) await update($, runs, all => (all ?? []).filter(run => run.id !== id)) // a question is no work
      await change(run => ({
        ...run,
        where,
        ...(failure === undefined ? { state: 'done', steps: run.steps.map(step => ({ ...step, state: 'done' })) } : { state: 'failed', failure }),
      }))
    }
  })

  // One bar stands for all calls after a prompt, until the next one. It opens to the steps, which stand above it: so it stays where it was clicked.
  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    const all = await read($, runs)
    if (e.props.hasSurvey || all.length === 0) return next(e)
    const { Box, Button, Text } = $.ui.resolve(e)
    const { Svg } = e.surface === 'terminal' ? {} : $.ui.resolve(e)
    const last = all.findLast(run => run.state === 'runs') ?? all.at(-1)! // agents can work beside each other
    const bad = last.state === 'failed' && (await read($, isOver)) ? last : undefined
    const state = last.state === 'failed' && !bad ? 'waits' : last.state
    const text = summary(all, last, bad !== undefined)
    const seconds = all.reduce((sum, run) => sum + run.seconds, 0)
    const open = await read($, isOpen)
    const lines = open ? linesOf(all, bad) : []
    const most = e.surface === 'terminal' ? Math.max(1, Math.min(SHOWN, e.props.maxRows - 2)) : SHOWN
    const earlier = Math.max(0, lines.length - most)
    return (
      <Box flexDirection="column">
        {open ? (
          <Box flexDirection="column" paddingLeft="lg">
            {earlier > 0 ? <Text dimColor>{`${earlier} earlier`}</Text> : null}
            {lines.slice(earlier).map(line =>
              line.state === undefined ? (
                <Text weight="semibold" wrap="truncate-end">{line.text}</Text>
              ) : (
                <Text dimColor={!line.isBad} color={line.isBad ? 'error' : undefined}>
                  {`${MARK[line.state]} ${line.text}`}
                </Text>
              ),
            )}
          </Box>
        ) : null}
        <Button key="offhandy" plain label={`Offhandy: ${text}`} onPress={() => update($, isOpen, open => !open)}>
          <Box gap="sm" alignItems="center">
            <Text dimColor>{open ? '▾' : '▸'}</Text>
            {Svg ? <Svg source={state === 'runs' ? WORKS : RESTS} width={24} height={24} alt="" /> : <Text color={COLOR[state]}>{MARK[state]}</Text>}
            <Box flexShrink={0}><Text weight="semibold">Offhandy</Text></Box>
            <Box flexShrink={1} minWidth={0}>
              {bad ? <Text color="error" wrap="truncate-end">{text}</Text> : <Text dimColor wrap="truncate-end">{text}</Text>}
            </Box>
            <Box flexShrink={0}><Text dimColor tabular>{seconds > 0 ? `${seconds.toFixed(1)} s` : ''}</Text></Box>
          </Box>
        </Button>
      </Box>
    )
  })
}
