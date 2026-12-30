import { reviewInstallSource } from './skill-source-guide'
import { Channel, invoke } from '@tauri-apps/api/core'
import type {
  AgentSkill,
  InstallSkillArgs,
  SkillInstallReview,
  InstallSkillResult,
  InstallSkillProgress,
  SkillInstallHistoryEntry,
  SkillUpdateResult,
} from '@/types/skills'

export type { AgentSkill, InstallSkillArgs, InstallSkillResult, SkillUpdateResult }

export async function scanAgentSkills(projectCwd?: string): Promise<AgentSkill[]> {
  return await invoke<AgentSkill[]>('scan_agent_skills', { projectCwd })
}

export async function checkSkillsUpdates(projectCwd?: string): Promise<AgentSkill[]> {
  return await invoke<AgentSkill[]>('check_agent_skills_updates', { projectCwd })
}

export async function updateAgentSkill(skillPath: string, force = false, expectedCommit?: string): Promise<SkillUpdateResult> {
  return await invoke<SkillUpdateResult>('update_agent_skill', { skillPath, force, expectedCommit })
}

export async function openSkillFolder(path: string): Promise<void> {
  return await invoke<void>('open_skill_folder', { path })
}

export async function installAgentSkill(
  args: InstallSkillArgs,
  onProgress: (progress: InstallSkillProgress) => void,
  confirmSource?: (review: SkillInstallReview) => Promise<boolean>,
): Promise<InstallSkillResult> {
  if (!confirmSource) throw new Error('Skill source review required')
  // Snapshot before the first await, including the exact retry targets.
  const request = { ...args, targetAgents: [...args.targetAgents] }
  const review = await reviewInstallSource(request)
  const expectedCommit = review.revision
  if (!await confirmSource(review)) throw new Error('Skill source review cancelled')
  const onProgressChannel = new Channel<InstallSkillProgress>(onProgress)
  return await invoke<InstallSkillResult>('install_agent_skill', { args: { ...request, expectedCommit }, onProgress: onProgressChannel })
}

export async function listSkillInstallHistory(offset = 0, query = '', status = 'all') {
  return await invoke<{ entries: SkillInstallHistoryEntry[]; hasMore: boolean; skipped: number }>(
    'list_skill_install_history', { offset, query, status },
  )
}

export async function uninstallAgentSkill(skillPath: string, projectCwd?: string): Promise<boolean> {
  return await invoke<boolean>('uninstall_agent_skill', { skillPath, projectCwd })
}
