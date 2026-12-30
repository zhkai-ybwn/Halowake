import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { flushPromises, mount, shallowMount } from '@vue/test-utils'
import { nextTick } from 'vue'
import AboutSettingsPanel from '@/components/settings/panels/AboutSettingsPanel.vue'
import viteBuild from '../../vite.config.ts?raw'
import rustLock from '../../src-tauri/Cargo.lock?raw'
import npmLock from '../../package-lock.json?raw'
import installerHooks from '../../src-tauri/installer-hooks.nsi?raw'
import { i18n } from '@/i18n'
import { useSkillExploreStore } from '@/stores/skill-explore'
import { useSkillsStore } from '@/stores/skills'
import { usePreferencesStore } from '@/stores/preferences'
import InstalledSkillsView from '@/components/skills/installed/InstalledSkillsView.vue'
import SkillExploreView from '@/components/skills/explore/SkillExploreView.vue'
import SkillInstallModal from '@/components/skills/explore/SkillInstallModal.vue'
import { GIT_REPO_STORAGE_KEY } from '@/constants/git'
import { fetchMock, setFetchHandler, setTauriInvokeHandler } from './setup'
import type { AgentSkill, CatalogSkill } from '@/types/skills'

vi.mock('naive-ui', async () => {
  const actual = await vi.importActual<typeof import('naive-ui')>('naive-ui')
  const { defineComponent, h } = await import('vue')
  return {
    ...actual,
    NModal: defineComponent({
      name: 'NModal',
      props: { show: { type: Boolean, default: false } },
      setup(props, { slots }) {
        return () => (props.show ? h('div', { class: 'mock-n-modal' }, slots.default?.()) : null)
      },
    }),
    useMessage: () => ({
      success: vi.fn(),
      error: vi.fn(),
      warning: vi.fn(),
      info: vi.fn(),
    }),
    useDialog: () => ({
      warning: vi.fn(),
      error: vi.fn(),
      info: vi.fn(),
    }),
  }
})

function makeCatalogSkill(overrides: Partial<CatalogSkill> & { id: string; name: string }): CatalogSkill {
  return {
    id: overrides.id,
    name: overrides.name,
    titleZh: overrides.titleZh ?? overrides.name,
    description: overrides.description ?? 'Test skill description',
    stage: overrides.stage ?? 'coding',
    category: overrides.category ?? 'general',
    author: overrides.author ?? { name: 'tester' },
    gitUrl: overrides.gitUrl ?? 'https://github.com/a/skills',
    subPath: overrides.subPath,
    stars: overrides.stars ?? 0,
    halowakeScore: overrides.halowakeScore ?? 80,
    badge: overrides.badge ?? 'community',
    metrics: overrides.metrics ?? {
      githubStars: 10,
      forks: 1,
      lastCommitDaysAgo: 5,
      issueCloseRate: 90,
      securityAuditPassed: true,
    },
    tags: overrides.tags ?? ['test'],
    recommendedWith: overrides.recommendedWith ?? [],
    howToUse: overrides.howToUse ?? 'Use in agent',
    compatibleAgents: overrides.compatibleAgents ?? ['codex'],
    isBundle: overrides.isBundle ?? false,
    bundleCount: overrides.bundleCount,
    subSkills: overrides.subSkills,
    sourceId: overrides.sourceId,
  }
}

function makeInstalledSkill(overrides: Partial<AgentSkill> & { id: string; name: string; path: string }): AgentSkill {
  return {
    id: overrides.id,
    catalogId: overrides.catalogId,
    name: overrides.name,
    description: overrides.description ?? 'Installed skill',
    version: overrides.version ?? '1.0.0',
    agentType: overrides.agentType ?? 'codex',
    agentLabel: overrides.agentLabel ?? 'Codex',
    associatedAgents: overrides.associatedAgents ?? ['codex'],
    path: overrides.path,
    installedAt: overrides.installedAt ?? 1700000000000,
    isGitRepo: overrides.isGitRepo ?? true,
    gitRemoteUrl: overrides.gitRemoteUrl,
    gitBranch: overrides.gitBranch ?? 'main',
    currentCommit: overrides.currentCommit ?? '1234567',
    isDirty: overrides.isDirty ?? false,
    canUninstall: overrides.canUninstall ?? true,
    externallyManaged: overrides.externallyManaged ?? false,
    hasUpdate: overrides.hasUpdate ?? false,
    commitsBehind: overrides.commitsBehind ?? 0,
  }
}

describe('Audit Evidence Baseline (converted from 2026-10-13-source-checks.mjs)', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
  })

  it('F08: does not treat a skill from a different repository as installed even if catalogId matches', () => {
    const exploreStore = useSkillExploreStore()
    exploreStore.catalogSkills = [
      makeCatalogSkill({
        id: 'repo-a',
        name: 'same',
        gitUrl: 'https://github.com/a/skills',
        subPath: 'skills/one',
      }),
    ]

    const installed: AgentSkill[] = [
      makeInstalledSkill({
        id: 'codex:same',
        name: 'same',
        path: 'C:/skills/same',
        catalogId: 'repo-a',
        gitRemoteUrl: 'https://github.com/b/skills',
      }),
    ]

    expect(exploreStore.isSkillInstalled('repo-a', installed)).toBe(false)
  })

  it('F04: does not report newly installed count > 0 when pipeline has missing member or skipped target', async () => {
    setTauriInvokeHandler(async (cmd: string) => {
      if (cmd === 'install_agent_skill') {
        return {
          success: true,
          message: 'already exists',
          installedPaths: [],
        }
      }
      return []
    })

    const exploreStore = useSkillExploreStore()
    exploreStore.catalogSkills = [
      makeCatalogSkill({
        id: 'repo-a',
        name: 'same',
        gitUrl: 'https://github.com/a/skills',
        subPath: 'skills/one',
      }),
    ]
    exploreStore.openPipelineInstallDialog({
      id: 'pipeline-test',
      title: 'Test Pipeline',
      subtitle: 'Sub',
      description: 'Desc',
      targetScenario: 'Scenario',
      badge: 'Core',
      icon: 'solar:rocket-2-linear',
      skills: ['repo-a', 'missing-skill'],
    })

    const res = await exploreStore.executeInstall('C:/tmp/project-a')
    expect(res.count).toBe(0)
    expect(res.success).toBe(false)
  })

  it('offers one named native radio group and restores the opener on cancel', async () => {
    const opener = document.createElement('button')
    document.body.append(opener)
    opener.focus()
    const store = useSkillExploreStore()
    const wrapper = mount(SkillInstallModal, { attachTo: document.body, global: { plugins: [i18n] } })
    const saved = JSON.stringify(store.installPreference)
    try {
      store.openInstallDialog(makeCatalogSkill({ id: 'choice', name: 'choice', gitUrl: 'https://github.com/demo/skills' }))
      await nextTick()
      const group = wrapper.get('[role="radiogroup"]')
      expect(group.attributes('aria-label')).toBeTruthy()
      const radios = group.findAll('input[type="radio"]')
      expect(radios.map(radio => radio.attributes('value'))).toEqual(['project', 'specific_agent', 'global'])
      expect(new Set(radios.map(radio => radio.attributes('name'))).size).toBe(1)
      await radios[2]!.setValue(true)
      expect((radios[2]!.element as HTMLInputElement).checked).toBe(true)
      ;(radios[2]!.element as HTMLInputElement).focus()
      await radios[2]!.trigger('keydown', { key: 'Escape' })
      await nextTick()
      expect(store.installModalVisible).toBe(false)
      expect(document.activeElement).toBe(opener)
      expect(JSON.stringify(store.installPreference)).toBe(saved)
    } finally { wrapper.unmount(); opener.remove() }
  })

  it('F11: reflects switched project context and does not mutate saved targetAgents when draft is cancelled', async () => {
    localStorage.setItem(GIT_REPO_STORAGE_KEY, 'C:/projects/project-a')
    const exploreStore = useSkillExploreStore()
    exploreStore.updateInstallPreference({
      targetMode: 'specific_agent',
      targetAgents: ['codex'],
      addToGitignore: true,
      remember: true,
    })

    const skill = makeCatalogSkill({
      id: 'skill-1',
      name: 'skill-one',
      gitUrl: 'https://github.com/a/skills',
    })
    exploreStore.openInstallDialog(skill)

    const wrapper = mount(SkillInstallModal, {
      global: {
        plugins: [i18n],
        stubs: {
          NModal: {
            template: '<div v-if="show"><slot /></div>',
            props: ['show'],
          },
        },
      },
    })

    // Toggle 'claude' in the modal draft, then cancel without confirming
    const agentCheckboxes = wrapper.findAll('.agents-checkbox-row input[type="checkbox"]')
    expect(agentCheckboxes.length).toBeGreaterThan(1)
    await agentCheckboxes[1].trigger('change')
    exploreStore.closeInstallDialog()
    await nextTick()

    expect(exploreStore.installPreference.targetAgents).toEqual(['codex'])
  })

  it('F07 (Batch B / T06): selecting a custom tag filter in InstalledSkillsView matches skills across agent dimension', async () => {
    const skillsStore = useSkillsStore()
    const exploreStore = useSkillExploreStore()

    skillsStore.skills = [
      makeInstalledSkill({
        id: 'codex:test',
        name: 'test',
        path: 'C:/skills/test',
        agentType: 'codex',
        associatedAgents: ['codex'],
      }),
    ]
    exploreStore.addSkillCustomCategory('codex:test', 'my-tag')

    const wrapper = mount(InstalledSkillsView, {
      global: {
        plugins: [i18n],
      },
    })
    await nextTick()

    const customPill = wrapper.find('.segmented-pill--custom')
    expect(customPill.exists()).toBe(true)
    await customPill.trigger('click')
    await nextTick()

    const rows = wrapper.findAll('.installed-skill-row')
    expect(rows.length).toBe(1)
  })

  it('refreshes installed stage counts and visible rows together when the catalog changes', async () => {
    const installed = useSkillsStore()
    const explore = useSkillExploreStore()
    await flushPromises()
    const entry = makeCatalogSkill({ id: 'sample', name: 'sample', stage: 'design' })
    installed.skills = [makeInstalledSkill({
      id: 'codex:sample',
      name: entry.name,
      path: 'C:/skills/sample',
      gitRemoteUrl: entry.gitUrl,
    })]
    explore.catalogSkills = [entry]
    const wrapper = shallowMount(InstalledSkillsView, { global: { plugins: [i18n] } })
    try {
      await wrapper.get('.dimension-toggle-btn:last-child').trigger('click')
      const stageTab = (key: string) => wrapper.findAll('.toolbar-filter-strip [role="tab"]')
        .find(button => button.get('span').text() === i18n.global.t(key))!
      await stageTab('skills.stageDesign').trigger('click')
      expect(stageTab('skills.stageDesign').get('.tab-badge').text()).toBe('1')
      expect(wrapper.findAll('.installed-skill-row')).toHaveLength(1)

      explore.catalogSkills = [{ ...entry, stage: 'testing' }]
      await nextTick()
      expect(stageTab('skills.stageDesign').classes()).toContain('active')
      expect(stageTab('skills.stageDesign').get('.tab-badge').text()).toBe('0')
      expect(wrapper.findAll('.installed-skill-row')).toHaveLength(0)
      expect(stageTab('skills.stageTesting').get('.tab-badge').text()).toBe('1')
      await stageTab('skills.stageTesting').trigger('click')
      expect(wrapper.findAll('.installed-skill-row')).toHaveLength(1)
    } finally {
      wrapper.unmount()
    }
  })

  it('F09 (Batch B / T06): default popular comparator in SkillExploreView is transitive across input permutations', async () => {
    const exploreStore = useSkillExploreStore()
    const a = makeCatalogSkill({
      id: 'skill-a',
      name: 'a',
      stars: 0,
      halowakeScore: 60,
      metrics: { githubStars: 100, forks: 0, lastCommitDaysAgo: 1, issueCloseRate: 90, securityAuditPassed: true },
    })
    const b = makeCatalogSkill({
      id: 'skill-b',
      name: 'b',
      stars: 0,
      halowakeScore: 76,
      metrics: { githubStars: 10, forks: 0, lastCommitDaysAgo: 1, issueCloseRate: 90, securityAuditPassed: true },
    })
    const c = makeCatalogSkill({
      id: 'skill-c',
      name: 'c',
      stars: 0,
      halowakeScore: 92,
      metrics: { githubStars: 1, forks: 0, lastCommitDaysAgo: 1, issueCloseRate: 90, securityAuditPassed: true },
    })

    exploreStore.catalogSkills = [a, b, c]
    const wrapper1 = mount(SkillExploreView, { global: { plugins: [i18n] } })
    await nextTick()
    const order1 = wrapper1.findAll('.skill-row-title strong, .skill-code-name').map(el => el.text())

    exploreStore.catalogSkills = [c, a, b]
    await nextTick()
    const order2 = wrapper1.findAll('.skill-row-title strong, .skill-code-name').map(el => el.text())

    expect(order1).toEqual(order2)
  })

  it('U03 (Batch C / T09): system theme change event updates resolvedTheme and data-theme attribute', () => {
    let changeListener: ((e: { matches: boolean }) => void) | undefined
    const mediaMock = {
      matches: false,
      addEventListener: vi.fn((_event: string, cb: (e: { matches: boolean }) => void) => {
        changeListener = cb
      }),
      removeEventListener: vi.fn(),
    }
    vi.spyOn(window, 'matchMedia').mockImplementation(() => mediaMock as unknown as MediaQueryList)

    const preferences = usePreferencesStore()
    preferences.initPreferences()
    expect(preferences.resolvedTheme).toBe('light')
    expect(document.documentElement.getAttribute('data-theme')).toBe('light')

    mediaMock.matches = true
    if (changeListener) {
      changeListener({ matches: true })
    }

    expect(preferences.resolvedTheme).toBe('dark')
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark')
  })

  it('Review: response catalog revision is checked before accepting hits', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 10))
    setTauriInvokeHandler(async cmd => cmd === 'search_skill_registry' ? {
      hits: [{id:'old',score:1,skill:makeCatalogSkill({id:'old',name:'old'}),matchReason:{tier:'exact',summary:'',matchedFields:[],matchedTerms:[]}}],
      totalMatched:1,matchTier:'exact',usedFallbackEngine:false,elapsedMs:1,catalogRevision:'stale-version'
    } : null)
    store.searchQuery = 'old'
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 210))
    expect(store.ftsSearchSkills?.map(s => s.id) ?? []).not.toContain('old')
  })

  it('cancels debounced catalog queries when the store is disposed', async () => {
    const store = useSkillExploreStore(createPinia())
    await flushPromises()
    const search = vi.fn()
    setTauriInvokeHandler(cmd => cmd === 'search_skill_registry' ? search() : null)
    vi.useFakeTimers()
    try {
      store.searchQuery = 'queued'
      await nextTick()
      expect(store.isSearching).toBe(true)
      store.$dispose()
      await vi.advanceTimersByTimeAsync(200)
      expect(search).not.toHaveBeenCalled()
    } finally {
      vi.useRealTimers()
    }
  })

  it('rejects a late catalog page after disposal without appending hits or scores', async () => {
    const store = useSkillExploreStore(createPinia())
    await flushPromises()
    const first = makeCatalogSkill({ id: 'first', name: 'probe-first' })
    const late = makeCatalogSkill({ id: 'late', name: 'probe-late' })
    let finishPage!: () => void
    setTauriInvokeHandler(cmd => cmd === 'search_skill_registry'
      ? new Promise(resolve => {
          finishPage = () => resolve({
            hits: [{ id: late.id, skill: late, score: 10 }],
            totalMatched: 2,
            hasMore: false,
          })
        })
      : null)
    store.searchQuery = 'probe'
    await nextTick()
    store.ftsSearchSkills = [first]
    store.totalMatched = 2
    store.hasMore = true
    const page = store.loadMoreSearchResults(2)
    expect(store.isLoadingMore).toBe(true)
    store.$dispose()
    finishPage()
    expect(await page).toBe(false)
    expect(store.ftsSearchSkills.map(skill => skill.id)).toEqual(['first'])
    expect(store.getSkillSearchScore(late.id)).toBeUndefined()
  })

  it('Review: equal-score backend relevance order remains unchanged in view', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 10))
    store.searchQuery = 'test'
    store.activeSort = 'relevance'
    const a = makeCatalogSkill({id:'skill-a',name:'test-a',metrics:{githubStars:1,forks:0,lastCommitDaysAgo:1,issueCloseRate:0,securityAuditPassed:false}})
    const b = makeCatalogSkill({id:'skill-b',name:'test-b',metrics:{githubStars:100,forks:0,lastCommitDaysAgo:1,issueCloseRate:0,securityAuditPassed:false}})
    store.ftsSearchSkills = [a, b]
    store.skillSearchScores = {'skill-a':100,'skill-b':100}
    const wrapper = mount(SkillExploreView,{global:{plugins:[i18n]}})
    await nextTick()
    expect(wrapper.findAll('.skill-row-title strong, .skill-code-name').map(el=>el.text())).toEqual(['test-a','test-b'])
    wrapper.unmount()
    store.searchQuery = ''
    await nextTick()
  })

  it('ReleaseReview: every advertised result is reachable after first 500 hits', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 10))
    store.searchQuery = 'utility'
    store.ftsSearchSkills = Array.from({ length: 500 }, (_, i) =>
      makeCatalogSkill({ id: `s-${i}`, name: `utility-${i}` })
    )
    store.totalMatched = 520
    store.hasMore = true
    store.isTruncated = false
    const wrapper = mount(SkillExploreView, { global: { plugins: [i18n] } })
    await nextTick()
    const jump = wrapper.find('.page-jump input')
    await jump.setValue('22')
    await jump.trigger('keydown.enter')
    await nextTick()
    const active = wrapper.find('.page-controls button[aria-current="page"]').text()
    expect(active).toBe('22')
    wrapper.unmount()
  })

  it('ReleaseReview: revision mismatch terminates or recovers loading', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 10))
    setTauriInvokeHandler(async cmd =>
      cmd === 'search_skill_registry'
        ? {
            hits: [],
            totalMatched: 0,
            matchTier: 'none',
            usedFallbackEngine: false,
            elapsedMs: 1,
            catalogRevision: 'different-server-version',
          }
        : null
    )
    store.searchQuery = 'revision-probe'
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 250))
    expect(store.isSearching).toBe(false)
  })

  it('Round3: first real snapshot revision search returns backend hits', async () => {
    setActivePinia(createPinia())
    const skill = makeCatalogSkill({ id: 'first-hit', name: 'first-hit' })
    setTauriInvokeHandler(async cmd =>
      cmd === 'load_skill_registry'
        ? { version: '1.4.1', updatedAt: 123, skills: [skill], pipelines: [] }
        : cmd === 'search_skill_registry'
          ? {
              hits: [
                {
                  id: skill.id,
                  score: 1,
                  skill,
                  matchReason: { tier: 'exact', summary: '', matchedFields: [], matchedTerms: [] },
                },
              ],
              totalMatched: 1,
              hasMore: false,
              isTruncated: false,
              matchTier: 'exact',
              usedFallbackEngine: false,
              elapsedMs: 1,
              catalogRevision: '1.4.1:123',
            }
          : null
    )
    const store = useSkillExploreStore()
    await new Promise(resolve => setTimeout(resolve, 20))
    store.searchQuery = 'first'
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 220))
    expect(store.ftsSearchSkills?.map(s => s.id)).toEqual(['first-hit'])
  })

  it('Round3: jumping beyond one incremental request actually renders target results', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await new Promise(resolve => setTimeout(resolve, 20))
    store.searchQuery = 'utility'
    await nextTick()
    await new Promise(resolve => setTimeout(resolve, 200))
    const items = Array.from({ length: 2200 }, (_, i) =>
      makeCatalogSkill({ id: `s-${i}`, name: `utility-${i}` })
    )
    store.ftsSearchSkills = items.slice(0, 500)
    store.totalMatched = 2200
    store.hasMore = true
    store.isTruncated = false
    setTauriInvokeHandler(async (cmd, args) => {
      if (cmd !== 'search_skill_registry') return null
      const req = (args as { request?: { offset?: number; limit?: number } })?.request ?? {}
      const offset = req.offset ?? 0
      const limit = req.limit ?? 500
      return {
        hits: items.slice(offset, offset + limit).map(skill => ({
          id: skill.id,
          skill,
          score: 1,
          matchReason: { tier: 'exact', summary: '', matchedFields: [], matchedTerms: [] },
        })),
        totalMatched: 2200,
        hasMore: offset + limit < 2200,
        isTruncated: false,
        matchTier: 'exact',
        usedFallbackEngine: false,
        elapsedMs: 1,
      }
    })
    const wrapper = mount(SkillExploreView, { global: { plugins: [i18n] } })
    await nextTick()
    const jump = wrapper.find('.page-jump input')
    await jump.setValue('92')
    await jump.trigger('keydown.enter')
    await new Promise(resolve => setTimeout(resolve, 100))
    await nextTick()
    const count = wrapper.findAll('.skill-row-title strong, .skill-code-name').length
    expect(count).toBe(16)
    wrapper.unmount()
  })

  it('Round4: newer page target is fulfilled while an earlier load is pending', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await new Promise(r => setTimeout(r, 20))
    store.searchQuery = 'utility'
    await nextTick()
    await new Promise(r => setTimeout(r, 200))

    const items = Array.from({ length: 2200 }, (_, i) =>
      makeCatalogSkill({ id: `s-${i}`, name: `utility-${i}` })
    )
    store.ftsSearchSkills = items.slice(0, 500)
    store.totalMatched = 2200
    store.hasMore = true

    let resolveFirst: ((value: unknown) => void) | undefined
    const calls: { offset?: number; limit?: number }[] = []
    const response = (offset: number, limit: number) => ({
      hits: items.slice(offset, offset + limit).map(skill => ({
        id: skill.id,
        skill,
        score: 1,
        matchReason: { tier: 'exact', summary: '', matchedFields: [], matchedTerms: [] },
      })),
      totalMatched: 2200,
      hasMore: offset + limit < 2200,
      isTruncated: false,
      matchTier: 'exact',
      usedFallbackEngine: false,
      elapsedMs: 1,
    })

    setTauriInvokeHandler(async (cmd, args) => {
      if (cmd !== 'search_skill_registry') return null
      const req = (args as { request?: { offset?: number; limit?: number } })?.request ?? {}
      calls.push(req)
      if (calls.length === 1) {
        return await new Promise(resolve => {
          resolveFirst = resolve
        })
      }
      return response(req.offset ?? 0, req.limit ?? 500)
    })

    const wrapper = mount(SkillExploreView, { global: { plugins: [i18n] } })
    await nextTick()
    const jump = wrapper.find('.page-jump input')
    await jump.setValue('22')
    await jump.trigger('keydown.enter')
    await nextTick()
    await jump.setValue('92')
    await jump.trigger('keydown.enter')
    await nextTick()

    resolveFirst?.(response(500, 28))
    await new Promise(r => setTimeout(r, 80))
    await nextTick()

    const rows = wrapper.findAll('.skill-row-title strong, .skill-code-name').length
    expect(calls[0]).toMatchObject({ offset: 500, limit: 28 })
    expect(calls[1]).toMatchObject({ offset: 528, limit: 1680 })
    expect(store.ftsSearchSkills?.length).toBe(2200)
    expect(store.isLoadingMore).toBe(false)
    expect(rows).toBe(16)
    wrapper.unmount()
  })

  it('Round4: changing query during pending page load does not write back old results', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await new Promise(r => setTimeout(r, 20))
    store.searchQuery = 'utility'
    await nextTick()
    await new Promise(r => setTimeout(r, 200))

    const items = Array.from({ length: 600 }, (_, i) =>
      makeCatalogSkill({ id: `s-${i}`, name: `utility-${i}` })
    )
    store.ftsSearchSkills = items.slice(0, 500)
    store.totalMatched = 600
    store.hasMore = true

    let resolvePending: ((value: unknown) => void) | undefined
    setTauriInvokeHandler(async cmd => {
      if (cmd === 'search_skill_registry') {
        return await new Promise(resolve => {
          resolvePending = resolve
        })
      }
      return null
    })

    const wrapper = mount(SkillExploreView, { global: { plugins: [i18n] } })
    await nextTick()
    const jump = wrapper.find('.page-jump input')
    await jump.setValue('22')
    await jump.trigger('keydown.enter')
    await nextTick()

    // Change search query while request is pending
    store.searchQuery = 'different'
    await nextTick()

    // Resolve old pagination response
    resolvePending?.({
      hits: items.slice(500, 528).map(skill => ({
        id: skill.id,
        skill,
        score: 1,
        matchReason: { tier: 'exact', summary: '', matchedFields: [], matchedTerms: [] },
      })),
      totalMatched: 600,
      hasMore: true,
      isTruncated: false,
      matchTier: 'exact',
      usedFallbackEngine: false,
      elapsedMs: 1,
    })
    await new Promise(r => setTimeout(r, 60))
    await nextTick()

    expect(store.ftsSearchSkills?.some(s => s.id === 's-500')).toBe(false)
    expect(store.ftsSearchSkills?.length).toBe(500)
    wrapper.unmount()
  })

  it('Round4: failed subsequent page exposes a visible retry action and clicking retry succeeds', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await new Promise(r => setTimeout(r, 20))
    store.searchQuery = 'utility'
    await nextTick()
    await new Promise(r => setTimeout(r, 200))

    const items = Array.from({ length: 520 }, (_, i) =>
      makeCatalogSkill({ id: `s-${i}`, name: `utility-${i}` })
    )
    store.ftsSearchSkills = items.slice(0, 500)
    store.totalMatched = 520
    store.hasMore = true

    let shouldFail = true
    setTauriInvokeHandler(async (cmd, args) => {
      if (cmd !== 'search_skill_registry') return null
      if (shouldFail) {
        throw new Error('pagination-offline-probe')
      }
      const req = (args as { request?: { offset?: number; limit?: number } })?.request ?? {}
      const offset = req.offset ?? 0
      const limit = req.limit ?? 20
      return {
        hits: items.slice(offset, offset + limit).map(skill => ({
          id: skill.id,
          skill,
          score: 1,
          matchReason: { tier: 'exact', summary: '', matchedFields: [], matchedTerms: [] },
        })),
        totalMatched: 520,
        hasMore: offset + limit < 520,
        isTruncated: false,
        matchTier: 'exact',
        usedFallbackEngine: false,
        elapsedMs: 1,
      }
    })

    const wrapper = mount(SkillExploreView, { global: { plugins: [i18n] } })
    await nextTick()
    const jump = wrapper.find('.page-jump input')
    await jump.setValue('22')
    await jump.trigger('keydown.enter')
    await new Promise(r => setTimeout(r, 40))
    await nextTick()

    expect(store.loadMoreError).toBe('pagination-offline-probe')
    const retryButtons = wrapper.findAll('button').filter(b => /重试|retry/i.test(b.text()))
    expect(retryButtons.length).toBeGreaterThan(0)

    // Now succeed on retry
    shouldFail = false
    await retryButtons[0].trigger('click')
    await new Promise(r => setTimeout(r, 60))
    await nextTick()

    expect(store.loadMoreError).toBeNull()
    expect(store.isLoadingMore).toBe(false)
    expect(store.ftsSearchSkills?.length).toBe(520)
    const rows = wrapper.findAll('.skill-row-title strong, .skill-code-name').length
    expect(rows).toBe(16) // 520 - 504 = 16 items on page 22
    wrapper.unmount()
  })

  it('Round4: changing filters clears old pagination error', async () => {
    setActivePinia(createPinia())
    const store = useSkillExploreStore()
    await new Promise(r => setTimeout(r, 20))
    store.searchQuery = 'utility'
    await nextTick()
    await new Promise(r => setTimeout(r, 200))
    store.ftsSearchSkills = Array.from({ length: 500 }, (_, i) =>
      makeCatalogSkill({ id: `s-${i}`, name: `utility-${i}` })
    )
    store.totalMatched = 520
    store.hasMore = true

    setTauriInvokeHandler(async cmd => {
      if (cmd === 'search_skill_registry') throw new Error('filter-error-probe')
      return null
    })

    const wrapper = mount(SkillExploreView, { global: { plugins: [i18n] } })
    await nextTick()
    const jump = wrapper.find('.page-jump input')
    await jump.setValue('22')
    await jump.trigger('keydown.enter')
    await new Promise(r => setTimeout(r, 40))
    await nextTick()

    expect(store.loadMoreError).toBe('filter-error-probe')

    // Change category filter
    store.selectedCategory = 'testing'
    await nextTick()
    expect(store.loadMoreError).toBeNull()
    wrapper.unmount()
  })
})



describe('Windows legacy install boundaries', () => {
  const code = installerHooks.split(/\r?\n/).map(line => line.trim())
    .filter(line => line && !line.startsWith(';')).join('\n')

  it('leaves files, shared shortcuts and uninstall keys untouched before installation', () => {
    const before = code.match(/!macro NSIS_HOOK_PREINSTALL\n([\s\S]*?)!macroend/)?.[1]
    expect(before).toBe('')
    expect(code).not.toMatch(/\b(?:Delete\w*|RMDir|Rename|WriteReg\w*|Exec\w*|SetShellVarContext all)\b/i)
    expect(code).not.toMatch(/Lumina|SMPROGRAMS|LOCALAPPDATA|HKCU|HKLM/i)
  })

  it('only creates a missing product link after checking for the installed binary', () => {
    const after = code.match(/!macro NSIS_HOOK_POSTINSTALL\n([\s\S]*?)!macroend/)?.[1] ?? ''
    const commands = after.trim().split('\n')
    expect(commands).toEqual([
      'IfFileExists "$INSTDIR\\${MAINBINARYNAME}.exe" 0 halowake_hook_done',
      'IfFileExists "$DESKTOP\\${PRODUCTNAME}.lnk" halowake_hook_done 0',
      'ClearErrors',
      'CreateShortcut "$DESKTOP\\${PRODUCTNAME}.lnk" "$INSTDIR\\${MAINBINARYNAME}.exe"',
      'IfErrors halowake_hook_done',
      '!insertmacro SetLnkAppUserModelId "$DESKTOP\\${PRODUCTNAME}.lnk"',
      'halowake_hook_done:',
    ])
  })
})

describe('offline distribution notices', () => {
  it('collects rendered dependencies and includes a local notice file in the production build', () => {
    expect(viteBuild).toContain('generateBundle')
    expect(viteBuild).toContain('third-party-manifest.json')
    expect(viteBuild).not.toContain('third-party-notices.txt')
    expect(viteBuild).toContain('renderedLength')
  })

  it('reads the bundled notice on demand as text only and retries a missing asset', async () => {
    setActivePinia(createPinia())
    let available = false
    setFetchHandler(async () => available
      ? new Response(JSON.stringify({ noticesText: 'Halowake third-party notices\nSolar 480 Design\n<b>fixture</b>' }), { status: 200 })
      : new Response('', { status: 404 }))
    const wrapper = shallowMount(AboutSettingsPanel, { global: { plugins: [i18n] } })
    try {
      expect(fetchMock).not.toHaveBeenCalled()
      const toggle = wrapper.get('[data-notices]')
      await toggle.trigger('click')
      await flushPromises()
      expect(wrapper.find('[role="alert"]').exists()).toBe(true)
      available = true
      await toggle.trigger('click')
      await flushPromises()
      expect(fetchMock.mock.calls.map(([url]) => url)).toEqual(['/third-party-manifest.json', '/third-party-manifest.json'])
      expect(wrapper.get('pre').text()).toContain('<b>fixture</b>')
      expect(wrapper.find('pre b').exists()).toBe(false)
    } finally { wrapper.unmount() }
  })
})

describe('distribution material review', () => {
  it('uses synthetic public examples and omits historical account data from source exports', () => {
    const readmes = import.meta.glob<string>('../../README*.md', { query: '?raw', eager: true, import: 'default' })
    const attributes = import.meta.glob<string>('../../.gitattributes', { query: '?raw', eager: true, import: 'default' })
    expect(Object.keys(readmes)).toHaveLength(3)
    for (const readme of Object.values(readmes)) {
      expect(readme).not.toMatch(/-preview\.png|lumina-workflow\.png|session-comparison\.csv/i)
      expect(readme).toContain('sample-orchard')
      expect(readme).toContain('docs/privacy.md')
    }
    const rules = Object.values(attributes).join('\n')
    for (const item of ['2026-11-03-work-report-session-comparison.csv', '2026-07-17-main-surfaces',
      'report-preview.png', 'git-assistant-preview.png.png', 'devdock-preview.png', 'lumina-workflow.png']) {
      expect(rules).toContain(item + ' export-ignore')
    }
  })

  it('rejects re-named material, copied identifiers and stale links without printing their contents', async () => {
    const script = '../../scripts/check-distribution.mjs'
    const { reviewMaterials } = await import(script)
    const marker = 'ffffffff-1111-2222-3333-444444444444'
    const fixture = { 'restricted.csv': 'test,' + marker, 'old.png': 'restricted image' }
    expect(() => reviewMaterials(fixture, { 'notice.txt': 'sample-orchard' })).not.toThrow()
    for (const contents of ['restricted image', 'Session ' + marker.toUpperCase(), '![example](../old.png)']) {
      expect(() => reviewMaterials(fixture, { 'renamed.bin': contents })).toThrow(/^Excluded test material found in distribution$/)
    }
  })
})

async function releaseProbe(script: string, checker = 'verify-release.py') {
  const moduleName = 'node:child_process'
  const { spawnSync } = await import(moduleName)
  const env = await import('node:' + 'process')
  const program = env.platform === 'win32' ? 'python' : 'python3'
  const code = [
    'import runpy,json,sys',
    `gate = runpy.run_path('scripts/${checker}')`,
    'data = json.load(sys.stdin)',
    script,
  ].join('\n')
  return (input: unknown) => {
    const result = spawnSync(program, ['-X', 'utf8', '-c', code], { input: JSON.stringify(input), encoding: 'utf8' })
    if (result.error) throw result.error
    if (result.status !== 0 && !result.stderr.includes('ValueError:')) throw new Error(result.stderr)
    return result.status
  }
}

describe('A04 Rust quality baseline', () => {
  const warning = (line: number, code: string) => ({
    reason: 'compiler-message',
    message: {
      level: 'warning', code: { code }, message: 'unused binding',
      spans: [{
        is_primary: true, file_name: 'src\\sample.rs', line_start: line, column_start: 2,
        text: [{ text: '  let value = 1;' }],
      }],
    },
  })
  const diff = (line: number, name = 'sample') =>
    `Diff in \\\\?\\C:\\repo\\src-tauri\\src\\sample.rs:${line}:\n-fn ${name}(){}\n+fn ${name}() {}\n`
  const original = { diagnostics: [warning(2, 'unused')], diff: diff(4), status: 1 }
  const run = () => releaseProbe([
    "before = gate['collect'](**data['before'])",
    "after = gate['collect'](**data['after'])",
    "gate['compare'](gate['baseline'](before, 'pinned'), after, data.get('tools', 'pinned'))",
  ].join('\n'), 'check-rust-quality.py')

  it('deduplicates lib/test output and ignores line shifts and resolved differences', async () => {
    const check = await run()
    const moved = { diagnostics: [warning(6, 'unused'), warning(6, 'unused')], diff: diff(10), status: 1 }
    expect(check({ before: original, after: moved })).toBe(0)
    expect(check({ before: original, after: { diagnostics: [], diff: '', status: 0 } })).toBe(0)
  })

  it('attributes toolchain macro warnings to the project call site across machines', async () => {
    const check = await run()
    const fromMacro = (root: string) => {
      const item = warning(44, 'unused')
      const span = item.message.spans[0]!
      Object.assign(span, {
        file_name: root + '/rustlib/core/src/macros/mod.rs',
        expansion: { span: { ...span, file_name: 'src/sample.rs', line_start: 10 } },
      })
      return { ...original, diagnostics: [item] }
    }
    expect(check({ before: fromMacro('C:/local'), after: fromMacro('D:/agent') })).toBe(0)
  })

  it('rejects substitutions at equal totals and repeated findings at separate locations', async () => {
    const check = await run()
    for (const change of [
      { diagnostics: [warning(2, 'other')] },
      { diagnostics: [warning(2, 'unused'), warning(7, 'unused')] },
      { diff: diff(4, 'other') },
      { diff: diff(4) + diff(10) },
    ]) {
      expect(check({ before: original, after: { ...original, ...change } })).toBe(1)
    }
  })

  it('does not accept unknown tools, broken rustfmt or a missing diagnostic location', async () => {
    const check = await run()
    expect(check({ before: original, after: original, tools: 'changed' })).toBe(1)
    const missing = warning(1, 'unknown')
    missing.message.spans = []
    for (const change of [{ status: 2 }, { diff: 'parse error' }, { diagnostics: [missing] }]) {
      expect(check({ before: original, after: { ...original, ...change } })).toBe(1)
    }
  })
})

describe('B05 production performance budgets', () => {
  const build = '../../scripts/check-frontend-performance.mjs'
  const timing = '../../scripts/measure-interactions.mjs'
  const devdock = 'src/views/devdock/DevDockView.vue'
  const markdown = 'src/views/markdown-preview/MarkdownPreviewView.vue'
  const manifest = {
    'index.html': { file: 'entry.js', css: ['app.css'], dynamicImports: [devdock, markdown] },
    [devdock]: { file: 'home.js', imports: ['common'], css: ['app.css', 'home.css'] },
    [markdown]: { file: 'reader.js', imports: ['common'], dynamicImports: ['charts'], css: ['reader.css'] },
    common: { file: 'shared.js', imports: ['index.html'] },
    charts: { name: 'mermaid.core', file: 'core.js', dynamicImports: ['flow', 'layout', 'extra'] },
    flow: { name: 'flowDiagram-v1', file: 'flow.js', imports: ['charts'] },
    layout: { name: 'dagre-v1', file: 'layout.js', imports: ['common'] },
    extra: { name: 'cynefin-v1', file: 'rare.js' },
  }

  it('counts shared JS and CSS once and does not charge unrelated charts to the first flowchart', async () => {
    const { resourceGroups } = await import(build)
    const groups = resourceGroups(manifest)
    expect(groups.entryJs).toEqual(['entry.js'])
    expect(groups.devdockJs.sort()).toEqual(['home.js', 'shared.js'])
    expect(groups.devdockCss).toEqual(['home.css'])
    expect(groups.diagramJs.sort()).toEqual(['core.js', 'flow.js', 'layout.js', 'reader.js'])
    expect(groups.diagramCss).toEqual(['reader.css'])
    expect(groups.cynefin).toEqual(['rare.js'])
  })

  it('fails on incomplete graphs and accidental eager loading of Mermaid', async () => {
    const { resourceGroups } = await import(build)
    expect(() => resourceGroups({ ...manifest, flow: undefined })).toThrow()
    expect(() => resourceGroups({ ...manifest, common: { file: 'a.js', imports: ['lost'] } })).toThrow()
    expect(() => resourceGroups({ ...manifest, [devdock]: { file: 'a.js', imports: ['charts'] } })).toThrow()
  })

  it('checks each metric at exactly ten percent without offsetting one increase against another', async () => {
    const { regressions } = await import(timing)
    const baseline = { entry: 1000, chart: 100 }
    expect(regressions(baseline, { entry: 1099, chart: 70 })).toEqual([])
    expect(regressions(baseline, { entry: 500, chart: 110 })).toEqual(['chart'])
    expect(() => regressions(baseline, { entry: 500 })).toThrow()
    expect(() => regressions(baseline, { entry: 500, chart: NaN })).toThrow()
  })

  it('uses a local diagram fixture only and never forwards native reads or writes', async () => {
    const { previewBridge } = await import(timing)
    const bridge = previewBridge()
    const sample = await bridge.invoke('read_markdown_file', { filePath: 'flow-sample.md' })
    expect(sample.content).toContain('```mermaid')
    expect(sample.content).toContain('flowchart TD')
    expect(await bridge.invoke('load_devdock_projects')).toEqual([])
    await expect(bridge.invoke('read_markdown_file', { filePath: 'other.md' })).rejects.toThrow()
    await expect(bridge.invoke('start_project_command')).rejects.toThrow()
  })

  it('accepts diagram readiness only for a rendered chart with an enabled source toggle', async () => {
    const { diagramReady } = await import(timing)
    const root = document.createElement('div')
    root.innerHTML = '<div class="md-mermaid-container"><div class="md-mermaid-viewport"></div>' +
      '<button disabled class="md-mermaid-view-toggle"></button></div>'
    expect(diagramReady(root)).toBe(false)
    root.querySelector('.md-mermaid-viewport')!.innerHTML = '<svg></svg>'
    expect(diagramReady(root)).toBe(false)
    root.querySelector('button')!.disabled = false
    expect(diagramReady(root)).toBe(true)
    root.querySelector('.md-mermaid-container')!.insertAdjacentHTML('beforeend', '<div class="md-mermaid-error"></div>')
    expect(diagramReady(root)).toBe(false)
  })

  it('requires both real control state changes before completing a timing sample', async () => {
    const { measureSession } = await import(timing)
    const fixture = document.createElement('div')
    const panel = document.createElement('aside')
    fixture.innerHTML = '<div class="layout-root"><button class="command-trigger"></button></div>' +
      '<div class="devdock-page"><button aria-pressed="false"></button><button aria-pressed="false"></button>' +
      '<section class="devdock-shell"></section></div>'
    document.body.append(fixture, panel)
    try {
      const show = fixture.querySelectorAll<HTMLButtonElement>('[aria-pressed]')[1]!
      const open = vi.fn(() => {
        fixture.innerHTML = '<div class="md-mermaid-container"><div class="md-mermaid-viewport"><svg></svg></div>' +
          '<button class="md-mermaid-view-toggle"></button><pre hidden class="md-mermaid-code"></pre></div>'
      })
      const measurement = measureSession(panel, open)
      await vi.waitFor(() => expect(panel.textContent).toContain('显示进程'))
      show.click()
      await nextTick()
      expect(panel.querySelector('button')).toBeNull()
      fixture.querySelector('.devdock-shell')!.classList.add('inspector-open')
      await vi.waitFor(() => expect(panel.querySelector('button')).not.toBeNull())
      panel.querySelector('button')!.click()
      await vi.waitFor(() => expect(panel.textContent).toContain('查看源码'))
      expect(open).toHaveBeenCalledOnce()
      const toggle = fixture.querySelector<HTMLButtonElement>('.md-mermaid-view-toggle')!
      toggle.onclick = () => { fixture.querySelector('pre')!.hidden = false }
      toggle.click()
      const sample = await measurement
      expect(sample.processMs).toBeGreaterThan(0)
      expect(sample.toggleMs).toBeGreaterThan(0)
    } finally {
      fixture.remove()
      panel.remove()
    }
  })

  it('uses independent medians of five complete foreground samples from the same environment', async () => {
    const { summarize } = await import(timing)
    const rows = [4, 7, 100, 5, 6].map((n, i) => ({
      environment: 'same', shellMs: n, devdockMs: 2 * n, processMs: 1 + i, diagramMs: 40 + i, toggleMs: 2 + i,
    }))
    expect(summarize(rows)).toEqual({ shellMs: 6, devdockMs: 12, processMs: 3, diagramMs: 42, toggleMs: 4 })
    expect(() => summarize(rows.slice(1))).toThrow()
    expect(() => summarize([...rows.slice(1), { ...rows[0], environment: 'other' }])).toThrow()
    expect(() => summarize([...rows.slice(1), { ...rows[0], toggleMs: 0 }])).toThrow()
  })
})

describe('runtime dependency review', () => {
  it('keeps the reviewed desktop and web runtime versions out of the original affected ranges', () => {
    const web: Record<string, { version: string }> = JSON.parse(npmLock).packages
    const rust = [...rustLock.matchAll(/^name = "([^"]+)"\r?\nversion = "([^"]+)"/gm)]
    const reviewed = {
      'vue-i18n': '11.4.14', '@intlify/core-base': '11.4.14', '@intlify/shared': '11.4.14',
      dompurify: '3.5.0', katex: '0.18.2', 'es-toolkit': '1.53.1',
      tauri: '2.11.1', zip: '9.0.5', 'libsqlite3-sys': '0.39.0', serde_json: '1.0.157',
    }
    for (const [name, minimum] of Object.entries(reviewed)) {
      const versions = [
        ...Object.entries(web).filter(([path]) => path.endsWith('node_modules/' + name)).map(([, p]) => p.version),
        ...rust.filter(([, crate]) => crate === name).map(([, , version]) => version),
      ]
      expect(versions.length, name).toBeGreaterThan(0)
      for (const version of versions) {
        expect(version, name).toMatch(/^\d+\.\d+\.\d+$/)
        expect(version.localeCompare(minimum, 'en', { numeric: true }), name).toBeGreaterThanOrEqual(0)
      }
    }
  })

  it('retains a decision for each original runtime group and checks the review before publishing', () => {
    const evidence = import.meta.glob<string>('../../docs/audits/2026-12-comprehensive/evidence/second-batch-advisory-review.csv', {
      query: '?raw', eager: true, import: 'default',
    })
    const workflow = import.meta.glob<string>('../../.github/workflows/release.yml', {
      query: '?raw', eager: true, import: 'default',
    })
    const rows = Object.values(evidence).join('').trim().split(/\r?\n/).slice(1)
    expect(rows).toHaveLength(76)
    expect(new Set(rows.map(row => row.split(',').slice(0, 4).join(','))).size).toBe(76)
    const gate = Object.values(workflow).join('')
    expect(gate).toContain('verify-release.py review')
    expect(gate.indexOf('verify-release.py review')).toBeLessThan(gate.indexOf('gh release edit'))
  })

  it('blocks unreviewed, expired and high-severity deferrals even when the file digest is current', async () => {
    const run = await releaseProbe([
      'from datetime import date',
      "key = ('npm', 'fixture', '1.0.0', 'test')",
      "gate['review_decisions']({key: {data['severity']}}, data['rows'], date(2026, 12, 26))",
    ].join('\n'))
    const row = { 生态: 'npm', 组件: 'fixture', 原版本: '1.0.0', 归并编号: 'test',
      处置: '限期复核', 复核日: '2026-12-26', 复查截止: '2027-01-09' }
    const check = (rows: typeof row[], severity = 'MODERATE') => run({ rows, severity })
    expect(check([row])).toBe(0)
    expect(check([{ ...row, 处置: '修复' }], 'HIGH')).toBe(0)
    expect(check([row], 'HIGH')).not.toBe(0)
    expect(check([row], 'CRITICAL')).not.toBe(0)
    expect(check([{ ...row, 复查截止: '2026-12-25' }])).not.toBe(0)
    expect(check([{ ...row, 处置: '待核实' }])).not.toBe(0)
    expect(check([])).not.toBe(0)
    expect(check([row, row])).not.toBe(0)
  }, 30_000)

  it('switches local dictionaries and interpolates a version in both languages', () => {
    const previous = i18n.global.locale.value
    try {
      i18n.global.locale.value = 'zh-CN'
      expect(i18n.global.t('updater.newVersionBadge', { version: '2.0.0' })).toBe('有新版本 v2.0.0')
      i18n.global.locale.value = 'en-US'
      expect(i18n.global.t('updater.newVersionBadge', { version: '2.0.0' })).toBe('New version v2.0.0')
    } finally { i18n.global.locale.value = previous }
  })
})

describe('toolchain contract', () => {
  it('keeps Cargo build artifacts out of the Vite watcher without losing frontend or Tauri config changes', async () => {
    const { mkdtemp, mkdir, writeFile, rm } = await import('node:fs/promises')
    const { tmpdir } = await import('node:os')
    const { join, resolve } = await import('node:path')
    const { createServer } = await import('vite')
    const root = await mkdtemp(join(tmpdir(), 'halowake-vite-watch-'))
    try {
      const tauri = join(root, 'src-tauri')
      const build = join(tauri, 'target', 'debug', 'build')
      await mkdir(build, { recursive: true })
      await writeFile(join(build, 'build_script_build.pdb'), '')
      await writeFile(join(tauri, 'tauri.conf.json'), '{}')
      await writeFile(join(root, 'App.vue'), '')
      const server = await createServer({
        root,
        configFile: resolve('vite.config.ts'),
        server: { middlewareMode: true, hmr: false },
        optimizeDeps: { noDiscovery: true },
      })
      try {
        await vi.waitFor(() => {
          const watched = server.watcher.getWatched()
          expect(watched[root]).toContain('App.vue')
          expect(watched[tauri]).toContain('tauri.conf.json')
        })
        const watched = server.watcher.getWatched()
        expect(watched[tauri]).not.toContain('target')
        expect(watched[build]).toBeUndefined()
      } finally {
        await server.close()
      }
    } finally {
      await rm(root, { recursive: true, force: true })
    }
  })

  it('uses one supported Node range for the lock, Volta and CI and tests the Cargo minimum', () => {
    const pkg = Object.values(import.meta.glob<{ engines: { node: string }; volta: { node: string } }>(
      '../../package.json', { eager: true, import: 'default' },
    ))[0]
    const config = Object.values(import.meta.glob<string>('../../src-tauri/Cargo.toml', {
      query: '?raw', eager: true, import: 'default',
    }))[0]
    const ci = Object.values(import.meta.glob<string>('../../.github/workflows/ci.yml', {
      query: '?raw', eager: true, import: 'default',
    }))[0]
    expect(pkg.engines?.node).toEqual(JSON.parse(npmLock).packages[''].engines?.node)
    expect(pkg.engines?.node).toContain('^22.23.5')
    expect(pkg.engines.node).toContain('^' + pkg.volta.node)
    expect(ci).toContain(pkg.volta.node)
    expect(ci).toContain('22.23.5')
    const minimum = config.match(/rust-version = "([^"]+)"/)?.[1]
    expect(minimum).toBe('1.90.0')
    expect(ci).toContain(minimum!)
    expect(ci).toContain('npm ci --engine-strict')
    expect(ci).not.toMatch(/cargo (?:test|build) (?!.*--locked)/)
  })
})

describe('release draft checks', () => {
  it('accepts GitHub temporary draft links only for the same repository, release and exact assets', async () => {
    const check = await releaseProbe("gate['inventory'](**data)")
    const version = '1.6.3'
    const base = 'https://github.com/fixture/project/releases/download/v1.6.3/'
    const packages = ['Halowake_1.6.3_x64-setup.exe', 'Halowake_1.6.3_amd64.AppImage',
      'Halowake_1.6.3_amd64.deb', 'Halowake_universal.app.tar.gz']
    const names = [...packages, ...packages.map(name => name + '.sig'), 'latest.json', 'Halowake_1.6.3_universal.dmg']
    const run = (prefix: string, corrupt = false) => {
      const assets = names.map((name, id) => ({
        name, id: id + 1, size: 10, digest: 'sha256:' + 'a'.repeat(64), state: 'uploaded',
        browser_download_url: (corrupt && !id ? base : prefix) + name,
      }))
      const metadata = { id: 1, draft: true, prerelease: false, tag_name: 'v' + version, assets }
      return check({ metadata, version, base })
    }
    const draft = base.replace('v1.6.3', 'untagged-123abc')
    expect(run(base)).toBe(0)
    expect(run(draft)).toBe(0)
    expect(run(draft, true)).not.toBe(0)
    expect(run(draft.replace('fixture', 'other'))).not.toBe(0)
    expect(run(draft + 'more/')).not.toBe(0)
    expect(run(base.replace('1.6.3', '1.6.2'))).not.toBe(0)
  }, 30_000)


  it('requires all targets, the installer-specific mappings and exact asset signatures', async () => {
    const check = await releaseProbe("gate['verify_manifest'](**data)")
    const version = '1.6.3'
    const base = 'https://github.com/fixture/project/releases/download/v' + version + '/'
    const windows = 'Halowake_1.6.3_x64-setup.exe'
    const linux = 'Halowake_1.6.3_amd64.AppImage'
    const deb = 'Halowake_1.6.3_amd64.deb'
    const mac = 'Halowake_universal.app.tar.gz'
    const signatures = Object.fromEntries([windows, linux, deb, mac].map(name => [name, 'test-' + name]))
    const entry = (name: string) => ({ url: base + name, signature: signatures[name] })
    const platforms: Record<string, { url: string; signature: string }> = {
      'windows-x86_64': entry(windows), 'windows-x86_64-nsis': entry(windows),
      'linux-x86_64': entry(linux), 'linux-x86_64-appimage': entry(linux), 'linux-x86_64-deb': entry(deb),
      'darwin-x86_64': entry(mac), 'darwin-aarch64': entry(mac),
      'darwin-x86_64-app': entry(mac), 'darwin-aarch64-app': entry(mac),
    }
    function run(change: (input: { manifest: { version: string; platforms: typeof platforms }; signatures: typeof signatures }) => void) {
      const input = structuredClone({ manifest: { version, platforms }, signatures, version, base })
      change(input)
      return check(input)
    }
    expect(run(() => {})).toBe(0)
    const changes: Parameters<typeof run>[0][] = [
      x => { delete x.manifest.platforms['darwin-aarch64'] },
      x => { delete x.manifest.platforms['linux-x86_64-deb'] },
      x => { delete x.signatures[windows] },
      x => { x.manifest.version = '1.6.2' },
      x => { x.manifest.platforms['darwin-x86_64'] = entry(linux) },
      x => { x.manifest.platforms['windows-x86_64'].signature = signatures[mac] },
      x => { x.manifest.platforms['linux-x86_64'].url = 'https://example.invalid/' + linux },
      x => { x.manifest.platforms['linux-x86_64'].url += '?extra' },
      x => { x.manifest.platforms['linux-x86_64'].url = base.replace('v1.6.3', 'untagged-123abc') + linux },
      x => { x.manifest.platforms['windows-i686'] = entry(windows) },
    ]
    for (const change of changes) expect(run(change)).not.toBe(0)
  }, 30_000)

  it('never publishes before checking the downloaded assets and release snapshot', () => {
    const workflow = Object.values(import.meta.glob<string>('../../.github/workflows/release.yml', {
      query: '?raw', eager: true, import: 'default',
    })).join('')
    const order = ['verify-release.py inventory', 'gh release download', 'verify-release.py assets',
      'verify-release.py unchanged', 'gh release edit'].map(step => workflow.indexOf(step))
    expect(order.every((value, index) => value >= 0 && (!index || value > order[index - 1]!))).toBe(true)
    expect(workflow).toMatch(/gh release create .*--draft/)
  })

  it('runs all platforms before signing and reserves release write access for the final job', () => {
    const flows = import.meta.glob<string>('../../.github/workflows/*.yml', {
      query: '?raw', eager: true, import: 'default',
    })
    const release = flows['../../.github/workflows/release.yml']
    const ci = flows['../../.github/workflows/ci.yml']
    for (const flow of [ci, release]) {
      expect(flow).not.toMatch(/uses: (?!\.\/)[^\s@]+@(?![a-f0-9]{40}\b)/)
      expect(flow).not.toMatch(/permissions:\s+contents: write\s+jobs:/)
    }
    for (const platform of ['windows-latest', 'macos-latest', 'ubuntu-22.04']) expect(ci).toContain(platform)
    const [build, signing] = release.split('\n  sign:\n')
    expect(build).toContain('uses: ./.github/workflows/ci.yml')
    expect(build).toContain('needs: [verify')
    expect(build).toContain('test "$GITHUB_REF_PROTECTED" = true')
    expect(build).toContain('git merge-base --is-ancestor "$GITHUB_SHA" refs/remotes/origin/main')
    expect(build).toContain('branches/main')
    expect(build).toContain('for environment in updater-signing release')
    expect(build).toContain('required_reviewers')
    expect(build).toContain('prevent_self_review')
    expect(build).toContain('custom_branch_policies')
    expect(build).not.toMatch(/contents: write|SIGNING_PRIVATE_KEY/)
    const [sign, publish] = signing.split('\n  publish:\n')
    expect(sign).toContain('needs: [build]')
    expect(sign).toContain('environment: updater-signing')
    expect(sign).not.toContain('contents: write')
    expect(sign.indexOf('verify-release.py collect')).toBeLessThan(sign.indexOf('TAURI_SIGNING_PRIVATE_KEY'))
    expect(publish).toContain('needs: [sign]')
    expect(publish).not.toContain('SIGNING_PRIVATE_KEY')
    expect(publish).toContain('contents: write')
  })

  it('stages exact build outputs, checks bytes before signing and maps each signature', async () => {
    const probe = await releaseProbe([
      'import tempfile',
      'from pathlib import Path',
      'from unittest.mock import patch',
      "source, version, base = 'a'*40, '1.6.3', 'https://example.invalid/download/'",
      'with tempfile.TemporaryDirectory() as tmp:',
      "    inbox, out = Path(tmp)/'inputs', Path(tmp)/'signed'",
      '    inbox.mkdir()',
      "    for platform, names in gate['packages'](version).items():",
      '        bundles = Path(tmp)/platform',
      "        (bundles/'macos/Halowake.app').mkdir(parents=True)",
      '        for name in names:',
      "            if not name.endswith('.app.tar.gz'): (bundles/'macos'/name).write_bytes(name.encode())",
      "        gate['stage'](platform, bundles, inbox/('unsigned-'+platform), version, source)",
      "    windows = inbox/'unsigned-windows'/gate['targets'](version)['windows-x86_64']",
      "    if data == 'changed': windows.write_bytes(b'changed')",
      "    if data == 'extra': windows.with_suffix('.zip').write_bytes(b'extra')",
      "    if data == 'missing': windows.unlink()",
      "    with patch.dict(gate['collect'].__globals__, check_formats=lambda f,v: checked.append((f,v))):",
      "        checked = []",
      "        gate['collect'](inbox, out, version, source)",
      "        assert checked == [(out, version)]",
      "    for name in set(gate['targets'](version).values()):",
      "        (out/(name+'.sig')).write_text('' if data == 'blank' else 'fixture-'+name, encoding='ascii')",
      "    gate['write_manifest'](out, version, base)",
      "    manifest = gate['load_json'](out/'latest.json')",
      "    for key, name in gate['targets'](version).items():",
      "        assert manifest['platforms'][key] == dict(url=base+name, signature='fixture-'+name)",
    ].join('\n'))
    expect(probe('ready')).toBe(0)
    for (const change of ['changed', 'extra', 'missing', 'blank']) expect(probe(change)).toBe(1)
  }, 30_000)

  it('rejects changes in provenance, target or package bytes before signing', async () => {
    const probe = await releaseProbe([
      "record = gate['build_record']('windows', 'a'*40, {'setup.exe':'b'*64})",
      "record.update(data)",
      "gate['verify_record'](record, 'windows', 'a'*40, {'setup.exe':'b'*64})",
    ].join('\n'))
    expect(probe({})).toBe(0)
    for (const delta of [{ source: 'c'.repeat(40) }, { platform: 'linux' }, { files: {} }, { files: { 'setup.exe': 'd'.repeat(64) } }]) {
      expect(probe(delta)).toBe(1)
    }
  })
})
