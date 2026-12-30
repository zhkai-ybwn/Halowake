import { beforeEach, describe, expect, it, vi } from 'vitest'
import { loadGitBranches, loadGitFileStats, loadGitSnapshot, type GitSnapshot } from '@/services/git/git-service'
import { useGitSnapshot } from '../useGitSnapshot'

const setCurrentProjectPath = vi.hoisted(() => vi.fn())
vi.mock('@/stores/workspace', () => ({ useWorkspaceStore: () => ({ setCurrentProjectPath }) }))
vi.mock('@/composables/useLocale', () => ({
  useLocale: () => ({ t: (key: string, params?: { path: string; reason: string }) => params ? `${params.path} ${params.reason}` : key }),
}))
vi.mock('@/services/git/git-profile-service', () => ({ ensureGitProjectProfile: vi.fn(async () => ({})) }))
vi.mock('@/services/git/git-service', () => ({ loadGitSnapshot: vi.fn(), loadGitFileStats: vi.fn(), loadGitBranches: vi.fn() }))

function snapshot(repoRoot: string, branch = 'main', rows: string[] = []): GitSnapshot {
  const status: GitSnapshot['status'] = rows.map(raw => {
    const x = raw[0]!
    const y = raw[1]!
    const untracked = x === '?'
    return { raw, x, y, path: raw.slice(3), type: untracked ? 'untracked' : 'modified', staged: !untracked && x !== ' ', unstaged: y !== ' ' }
  })
  return {
    repoRoot, repoPath: repoRoot, branch, status, stagedFiles: [], stagedDiff: '', fileStats: [], branches: [],
    repositoryState: {
      hasCommits: true, upstreamGone: false, ahead: 0, behind: 0, mergeInProgress: false, rebaseInProgress: false,
    },
  }
}

describe('Git repository snapshot', () => {
  it('keeps case-distinct recent roots separate and reuses the same resolved root', async () => {
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/work/App')).mockResolvedValueOnce(snapshot('/work/app')).mockResolvedValueOnce(snapshot('/work/App'))
    const state = useGitSnapshot()
    await state.selectRepository('/work/App')
    await state.selectRepository('/work/app')
    await state.selectRepository('/work/alias')
    expect(state.recentRepos.value.map(r => r.path)).toEqual(['/work/App', '/work/app'])
    state.removeRecentRepo('/work/app')
    expect(state.recentRepos.value.map(r => r.path)).toEqual(['/work/App'])
  })

  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(loadGitSnapshot).mockReset()
    localStorage.clear()
    vi.mocked(loadGitFileStats).mockResolvedValue([])
  })

  it('keeps the last accepted repository when the selected directory is invalid', async () => {
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/valid')).mockRejectedValueOnce('Not a repository')
    const state = useGitSnapshot()
    await state.selectRepository('/valid')
    await state.selectRepository('/invalid')
    expect(state.displayRepoPath.value).toBe('/valid')
    expect(state.snapshot.value?.repoRoot).toBe('/valid')
    expect(state.error.value).toBe('/invalid Not a repository')
    expect(setCurrentProjectPath).toHaveBeenCalledExactlyOnceWith('/valid')
  })

  it('keeps rows during refresh and remaps only valid selected paths', async () => {
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/repo', 'main', [' M a.ts', ' M b.ts']))
    const state = useGitSnapshot()
    await state.selectRepository('/repo')
    state.selectedRaws.value = [' M a.ts', ' M b.ts']
    let finish!: (value: GitSnapshot) => void
    vi.mocked(loadGitSnapshot).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    const pending = state.handleRefresh()
    expect(state.snapshot.value?.status.map(file => file.raw)).toEqual([' M a.ts', ' M b.ts'])
    expect(state.selectedRaws.value).toEqual([' M a.ts', ' M b.ts'])
    finish(snapshot('/repo', 'main', ['M  a.ts', '?? c.ts']))
    await pending
    expect(state.selectedRaws.value).toEqual(['M  a.ts'])
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/repo', 'other', ['M  a.ts']))
    await state.handleRefresh()
    expect(state.selectedRaws.value).toEqual([])
  })

  it('shares a manual refresh and loads statistics once for the current tracked paths', async () => {
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/repo'))
    const state = useGitSnapshot()
    await state.selectRepository('/repo')
    let finish!: (value: GitSnapshot) => void
    const pending = new Promise<GitSnapshot>(resolve => { finish = resolve })
    vi.mocked(loadGitSnapshot).mockReturnValue(pending)
    const burst = [state.handleRefresh(), state.handleRefresh(), state.handleRefresh()]
    const calls = vi.mocked(loadGitSnapshot).mock.calls.length
    finish(snapshot('/repo', 'main', [' M literal[1].ts', '?? new.md', 'MM both.txt', 'M  staged.ts']))
    await Promise.all(burst)
    expect(calls).toBe(2)
    expect(loadGitFileStats).toHaveBeenCalledExactlyOnceWith('/repo', ['literal[1].ts', 'both.txt'])
    expect(setCurrentProjectPath).toHaveBeenCalledTimes(2)
    expect(state.loading.value).toBe(false)
  })

  it('queues one fresh read after writes and never publishes the pre-write result', async () => {
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/repo'))
    const state = useGitSnapshot()
    await state.selectRepository('/repo')
    let finish!: (value: GitSnapshot) => void
    vi.mocked(loadGitSnapshot).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
      .mockResolvedValue(snapshot('/repo', 'after'))
    const first = state.handleRefresh()
    const writes = [state.loadSnapshotByPath('/repo'), state.refreshCurrentSnapshot('/repo', true)]
    const repeated = state.handleRefresh()
    const before = vi.mocked(loadGitSnapshot).mock.calls.length
    finish(snapshot('/repo', 'old', [' M stale.ts']))
    const [, current] = await Promise.all(writes)
    await Promise.all([first, repeated])
    expect(before).toBe(2)
    expect(loadGitSnapshot).toHaveBeenCalledTimes(3)
    expect(loadGitFileStats).not.toHaveBeenCalled()
    expect(current?.branch).toBe('after')
    expect(state.snapshot.value?.branch).toBe('after')
    expect(state.loading.value).toBe(false)
  })

  it('drops queued work on switch, rejects late stats and never refreshes a hidden view manually', async () => {
    let active = true
    const state = useGitSnapshot(() => active)
    let finishStats!: (value: GitSnapshot['fileStats']) => void
    vi.mocked(loadGitFileStats).mockReturnValueOnce(new Promise(resolve => { finishStats = resolve }))
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/one', 'main', [' M one.ts']))
    await state.selectRepository('/one')
    active = false
    vi.mocked(loadGitSnapshot).mockResolvedValue(snapshot('/one'))
    await state.handleRefresh()
    const hiddenCalls = vi.mocked(loadGitSnapshot).mock.calls.length
    active = true
    let finish!: (value: GitSnapshot) => void
    vi.mocked(loadGitSnapshot).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
      .mockImplementation(async path => snapshot(path))
    const pending = [state.handleRefresh(), state.loadSnapshotByPath('/one')]
    await state.selectRepository('/two')
    finish(snapshot('/one', 'late'))
    finishStats([{ path: 'one.ts', added: 2, removed: 0 }])
    await Promise.all(pending)
    expect(hiddenCalls).toBe(1)
    expect(vi.mocked(loadGitSnapshot).mock.calls.map(([path]) => path)).toEqual(['/one', '/one', '/two'])
    expect(state.displayRepoPath.value).toBe('/two')
    expect(state.snapshot.value?.fileStats).toEqual([])
    expect(state.loading.value).toBe(false)
  })

  it('recovers from a failed pending read and keeps only the latest queued repository selection', async () => {
    const state = useGitSnapshot()
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/one'))
    await state.selectRepository('/one')
    let reject!: (error: Error) => void
    vi.mocked(loadGitSnapshot).mockReturnValueOnce(new Promise((_, fail) => { reject = fail }))
      .mockResolvedValueOnce(snapshot('/one', 'updated'))
    const pending = state.handleRefresh()
    const fresh = state.refreshCurrentSnapshot('/one', true)
    reject(new Error('stale read'))
    await pending
    expect((await fresh)?.branch).toBe('updated')
    expect(state.error.value).toBe('')
    expect(state.loading.value).toBe(false)
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/one', 'latest'))
    await state.handleRefresh()
    expect(state.snapshot.value?.branch).toBe('latest')
    expect(loadGitSnapshot).toHaveBeenCalledTimes(4)
  })

  it('loads branches on demand, shares the pending request, and drops stale branch results on switch', async () => {
    vi.mocked(loadGitSnapshot).mockResolvedValueOnce(snapshot('/one')).mockResolvedValueOnce(snapshot('/two'))
    let finish!: (value: Awaited<ReturnType<typeof loadGitBranches>>) => void
    vi.mocked(loadGitBranches).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    const state = useGitSnapshot()
    await state.selectRepository('/one')
    expect(loadGitBranches).not.toHaveBeenCalled()
    const branchesForFirst = state.ensureBranches()
    expect(state.ensureBranches()).toBe(branchesForFirst)
    await state.selectRepository('/two')
    finish([{ name: 'first', kind: 'local', current: true }])
    await branchesForFirst
    expect(state.branches.value).toBeNull()
    vi.mocked(loadGitBranches).mockResolvedValueOnce([{ name: 'second', kind: 'local', current: true }])
    await state.ensureBranches()
    expect(loadGitBranches).toHaveBeenLastCalledWith('/two')
    expect(state.branches.value?.[0].name).toBe('second')
  })
})
