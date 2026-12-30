import { invoke } from '@tauri-apps/api/core'

export async function openGitLogWindow(repoPath: string, filePath: string, branch: string) {
  await invoke('open_read_window', { target: { kind: 'log', repoPath, filePath, branch } })
}
