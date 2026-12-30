import type { CodexReportSession } from '@/types/codex-report'
import { renderWorkRecord } from '@/utils/codex-report'

export type FullReportCopyRequest = {
  range: [number, number]
  sessions: CodexReportSession[]
  prompt: string
  outputLanguage: 'zh-CN' | 'en-US'
}

self.onmessage = ({ data }: MessageEvent<FullReportCopyRequest>) => {
  const record = renderWorkRecord(data.sessions, ...data.range, data.outputLanguage)
  self.postMessage(`${data.prompt.trim()}\n\n---\n\n${record}`)
}
