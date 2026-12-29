export type OffhandyStep = { text: string; state: 'waits' | 'runs' | 'done' | 'failed' }

/** One tool call that uses Offhandy. */
export type OffhandyRun = {
  id: string
  /** The prompt of the user that it belongs to. */
  turn: number
  where: string
  steps: OffhandyStep[]
  startedAt: number
  seconds: number
  state: 'runs' | 'done' | 'failed'
  failure?: string
}

declare module 'claude-code' {
  interface PluginState {
    offhandy: { runs: OffhandyRun[]; turn: number; opened: number[] }
  }
}
