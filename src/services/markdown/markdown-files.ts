import { invoke } from '@tauri-apps/api/core'

export function markdownIssue(error: unknown, t: (key: string) => string) {
  const message = error instanceof Error ? error.message : String(error)
  if (!message) return ''
  if (message.includes('MARKDOWN_PREVIEW_LIMIT')) return t('markdownPreview.editorLimit')
  if (/受保护|可靠解码/.test(message)) return t('markdownPreview.unverifiedText')
  return t('markdownPreview.readFailed')
}

export interface MarkdownFileInfo {
  path: string
  name: string
  content: string
  truncated?: boolean
  size: number
  modifiedAt: number | null
}

export interface MarkdownFileMetadata {
  path: string
  name: string
  size: number
  modifiedAt: number | null
}

export async function readMarkdownFile(filePath: string): Promise<MarkdownFileInfo> {
  return await invoke<MarkdownFileInfo>('read_markdown_file', { filePath })
}

export async function getMarkdownMetadata(filePath: string): Promise<MarkdownFileMetadata> {
  return await invoke<MarkdownFileMetadata>('get_markdown_file_metadata', { filePath })
}

export async function getInitialMarkdownFile(): Promise<string | null> {
  return await invoke<string | null>('get_initial_markdown_file')
}

export async function openMarkdownInEditor(filePath: string): Promise<void> {
  await invoke('open_markdown_in_editor', { filePath })
}

export async function openMarkdownStandaloneWindow(filePath: string): Promise<void> {
  await invoke('open_read_window', { target: { kind: 'markdown', filePath } })
}
