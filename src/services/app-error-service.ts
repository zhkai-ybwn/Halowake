import { invoke } from '@tauri-apps/api/core'

// Keep the stage and error code before a sensitive value. Never pass an Error
// object to the console: its stack and cause may include private paths.
const sensitive = /authorization|bearer|cookie|token|password|passwd|api[-_]?key|secret|credential|private[-_]?key|access[-_]?key|session[-_]?id|(?:auth|sig|signature)[:=]|x[-_]?auth|client[-_]?key|gh[pso]_|github_pat_|sk-|glpat-|xox[bp]-|:\/\/|:[\\/]|\\\\|(?:^|[="'([:：,])(?:~?\/|~\\)|^(?:--(?:key|auth|pass)|basic|-p)(?:=|$)/i

export function diagnosticText(input: string): string {
  const plain = input.slice(0, 2049)
    .replace(/\u001B\[[0-?]*[ -/]*[@-~]/g, '')
    .replace(/\s/g, ' ')
    .replace(/[\u0000-\u001f\u007f]/g, '')
  const words = plain.split(' ')
  const index = words.findIndex(word => !/^\/[dsc]$/i.test(word) && sensitive.test(word))
  if (index >= 0) words.splice(index, words.length, '[redacted]')
  const result = words.join(' ')
  return result.length <= 2048 ? result : result.slice(0, 2047) + '…'
}

export function errorMessage(error: unknown) {
  return diagnosticText(error instanceof Error ? error.message : String(error))
}

export function reportError(context: string, error: unknown) {
  const message = errorMessage(error)
  const stage = diagnosticText(context).slice(0, 100)
  console.error(`[${stage}]`, message)
  void invoke('log_frontend_error', { context: stage, message }).catch(() => undefined)
  return message
}

export function copyableDiagnostics(lines: ReadonlyArray<{ level: string; stream: string; text: string }>) {
  const parts: string[] = []
  let remaining = 65_536
  for (const line of lines) {
    const text = `[${line.level.toUpperCase()}] [${line.stream}] ${diagnosticText(line.text)}`
    if (text.length > remaining) {
      if (remaining > 0) parts.push('…')
      break
    }
    parts.push(text)
    remaining -= text.length + 1
  }
  return parts.join('\n')
}
