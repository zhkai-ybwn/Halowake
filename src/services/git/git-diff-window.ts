import { invoke } from '@tauri-apps/api/core'

export type GitDiffRequest =
  | {
      kind: 'working-tree'
      repoPath: string
      filePath: string
      mode: 'unstaged' | 'staged' | 'head'
    }
  | {
      kind: 'commit'
      repoPath: string
      filePath: string
      hash: string
    }

export async function openGitDiffWindow(target: GitDiffRequest) {
  await invoke('open_read_window', { target })
}
