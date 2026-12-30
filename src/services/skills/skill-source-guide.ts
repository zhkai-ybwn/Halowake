import { invoke } from '@tauri-apps/api/core'
import type { CatalogSkill, InstallSkillArgs, SkillInstallReview } from '@/types/skills'

export interface SkillSourceGuide {
  kind: 'SKILL.md' | 'README'
  path: string
  text: string
  url: string
}

const MAX_GUIDE_BYTES = 500_000
const guideCache = new Map<string, SkillSourceGuide[]>()
const pending = new Map<string, Promise<SkillSourceGuide[]>>()

function githubRepository(gitUrl: string): string | null {
  const match = /^https:\/\/github\.com\/([A-Za-z0-9_.-]+)\/([A-Za-z0-9_.-]+?)(?:\.git)?\/?$/.exec(gitUrl)
  return match ? `${match[1]}/${match[2]}` : null
}

async function resolveRevision(gitUrl: string): Promise<string> {
  const revision = await invoke<string>('resolve_skill_revision', { gitUrl })
  if (!/^[a-f0-9]{40}$/.test(revision)) throw new Error('Invalid skill revision')
  return revision
}

export async function reviewInstallSource(args: InstallSkillArgs): Promise<SkillInstallReview> {
  const repository = githubRepository(args.gitUrl)
  const path = args.subPath || ''
  if (!repository || (path && (path.includes('\\') || path.trim() !== path ||
    path.split('/').some(part => !part || part === '.' || part === '..')))) {
    throw new Error('Invalid skill source')
  }
  const revision = await resolveRevision(args.gitUrl)
  const guide = await readFile(repository, revision, path ? path + '/SKILL.md' : 'SKILL.md', 'SKILL.md')
  if (!guide) throw new Error('Cannot preview SKILL.md for this revision')
  return { ...args, targetAgents: [...args.targetAgents], revision, text: guide.text, url: guide.url }
}

async function readFile(repository: string, revision: string, path: string, kind: SkillSourceGuide['kind']): Promise<SkillSourceGuide | null> {
  const encodedPath = path.split('/').map(encodeURIComponent).join('/')
  let response: Response
  try {
    response = await fetch(`https://raw.githubusercontent.com/${repository}/${revision}/${encodedPath}`, {
      credentials: 'omit', referrerPolicy: 'no-referrer', redirect: 'error',
      signal: AbortSignal.timeout(5000),
    })
    if (!response.ok && response.status !== 404) throw new Error(`GitHub Raw HTTP ${response.status}`)
  } catch {
    // A fallback must refer to the same commit as the primary request.
    response = await fetch(`https://cdn.jsdelivr.net/gh/${repository}@${revision}/${encodedPath}`, {
      credentials: 'omit', referrerPolicy: 'no-referrer', redirect: 'error',
      signal: AbortSignal.timeout(8000),
    })
  }
  if (response.status === 404) return null
  if (!response.ok) throw new Error(`Skill guide HTTP ${response.status}`)
  if (Number(response.headers.get('content-length') || 0) > MAX_GUIDE_BYTES) return null

  const text = await response.text()
  if (!text || new TextEncoder().encode(text).length > MAX_GUIDE_BYTES) return null
  return {
    kind,
    path,
    text,
    url: `https://github.com/${repository}/blob/${revision}/${encodedPath}`,
  }
}

async function firstAvailable(repository: string, revision: string, paths: string[], kind: SkillSourceGuide['kind']): Promise<SkillSourceGuide | null> {
  for (const path of paths) {
    const guide = await readFile(repository, revision, path, kind)
    if (guide) return guide
  }
  return null
}

export async function loadSkillSourceGuides(skill: CatalogSkill): Promise<SkillSourceGuide[]> {
  const repository = githubRepository(skill.gitUrl)
  if (!repository) return []
  const subPath = skill.subPath?.split('/').filter(Boolean) || []
  if (subPath.some(part => part === '.' || part === '..')) return []

  const revision = await resolveRevision(skill.gitUrl)
  const key = `${repository}/${revision}/${subPath.join('/')}`
  const cached = guideCache.get(key)
  if (cached) return cached
  const existing = pending.get(key)
  if (existing) return existing

  const task = (async () => {
    const prefix = subPath.length ? `${subPath.join('/')}/` : ''
    const [skillGuide, readme] = await Promise.allSettled([
      firstAvailable(repository, revision, [`${prefix}SKILL.md`], 'SKILL.md'),
      firstAvailable(repository, revision, [
        ...(prefix ? [`${prefix}README.md`, `${prefix}readme.md`] : []),
        'README.md',
        'readme.md',
      ], 'README'),
    ])
    const guides = [skillGuide, readme]
      .filter((result): result is PromiseFulfilledResult<SkillSourceGuide | null> => result.status === 'fulfilled')
      .map(result => result.value)
      .filter((guide): guide is SkillSourceGuide => guide !== null)

    if (guides.length) {
      guideCache.set(key, guides)
      return guides
    }
    const error = [skillGuide, readme].find(result => result.status === 'rejected')
    if (error?.status === 'rejected') throw error.reason
    return []
  })()
  pending.set(key, task)
  try {
    return await task
  } finally {
    pending.delete(key)
  }
}
