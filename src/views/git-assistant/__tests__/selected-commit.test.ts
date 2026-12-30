import { flushPromises, shallowMount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { defineComponent, ref } from 'vue'
import { useGitCommit } from '@/composables/git-assistant/useGitCommit'
import type { GitAssistantFileView } from '../git-assistant.types'
import { describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { isMacPlatform } from '@/utils/platform-shortcuts'
import { GIT_REPO_STORAGE_KEY } from '@/constants/git'
import { useAiSettingsStore } from '@/stores/ai-settings'
import { invokeMock, setTauriInvokeHandler } from '@/test/setup'
import ModelSettingsPanel from '@/components/settings/panels/ModelSettingsPanel.vue'
import { modelDestination } from '@/services/ai-settings-service'
import type { AiModelConfig } from '@/types/ai-settings'
import GitAssistantView from '../GitAssistantView.vue'
import GitCommandDialog from '../components/GitCommandDialog.vue'
import GitCommitAssistant from '../components/GitCommitAssistant.vue'

vi.mock('naive-ui', async importOriginal => ({
  ...await importOriginal<typeof import('naive-ui')>(),
  useDialog: () => ({ warning: warnMock }),
}))
const { listenMock, warnMock } = vi.hoisted(() => ({ listenMock: vi.fn(), warnMock: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }))

describe('Git Assistant selected-file commit', () => {
  it('does not submit from the keyboard while the cached Git view is inactive', async () => {
    const wrapper = shallowMount(GitCommitAssistant, {
      global: { plugins: [createPinia(), i18n] },
      props: {
        committing: false, pulling: false, pushing: false, submitDisabled: false,
        selectedCount: 1, title: 'A change', body: '', shortcutsActive: false,
      },
    })
    const pressShortcut = () => window.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'Enter', ctrlKey: !isMacPlatform, metaKey: isMacPlatform, cancelable: true,
    }))
    try {
      pressShortcut()
      expect(wrapper.emitted('submit')).toBeUndefined()
      await wrapper.setProps({ shortcutsActive: true })
      pressShortcut()
      expect(wrapper.emitted('submit')).toHaveLength(1)
    } finally {
      wrapper.unmount()
    }
  })

  it('shows both rename paths and requires confirmation before committing staged removals', async () => {
    const repoPath = '/projects/example'
    const snapshot = {
      repoPath, repoRoot: repoPath, branch: 'main',
      status: [
        { raw: 'R  to.ts', path: 'to.ts', originalPath: 'from.ts', x: 'R', y: ' ', type: 'renamed', staged: true },
        { raw: 'D  local.txt', path: 'local.txt', x: 'D', y: ' ', type: 'deleted', staged: true },
      ],
      stagedFiles: ['to.ts', 'local.txt'], stagedDiff: '', fileStats: [], repositoryState: { hasCommits: true },
    }
    localStorage.setItem(GIT_REPO_STORAGE_KEY, repoPath)
    setTauriInvokeHandler(command => {
      if (command === 'load_git_snapshot') return snapshot
      if (command === 'load_git_file_diff') return { diff: 'file diff' }
      if (command === 'commit_git_changes') return { committed: true, command: 'git commit', stdout: '', stderr: '', message: 'ok' }
      return []
    })
    const wrapper = shallowMount(GitAssistantView, {
      global: { plugins: [createPinia(), i18n], stubs: { GitChangeExplorer: false, GitCommitAssistant: false } },
    })
    try {
      await flushPromises()
      expect(wrapper.text()).toContain('from.ts')
      const boxes = wrapper.findAll('.file-row input[type="checkbox"]')
      for (const box of boxes) await box.setValue(true)
      await wrapper.get('.field-input').setValue('remove from index')
      await wrapper.get('.commit-submit-btn').trigger('click')
      await flushPromises()
      const dialog = warnMock.mock.calls.at(-1)?.[0]
      expect(dialog.content().children).toContain('local.txt')
      dialog.onNegativeClick()
      await flushPromises()
      expect(invokeMock.mock.calls.some(([name]) => name === 'commit_git_changes')).toBe(false)
      await wrapper.get('.commit-submit-btn').trigger('click')
      warnMock.mock.calls.at(-1)?.[0].onPositiveClick()
      await flushPromises()
      expect(invokeMock).toHaveBeenCalledWith('commit_git_changes', {
        payload: expect.objectContaining({ confirmedDeletions: ['local.txt'] }),
      })
    } finally {
      wrapper.unmount()
    }
  })

  it.each(['partial selection', 'no changes'])('keeps the draft without offering push for %s', async outcome => {
    const repoPath = '/projects/example'
    const path = 'src/publish.ts'
    const partial = outcome === 'partial selection'
    const message = partial ? `Staged and working versions differ for ${path}` : 'No commit created'
    localStorage.setItem(GIT_REPO_STORAGE_KEY, repoPath)
    listenMock.mockResolvedValue(() => {})
    setTauriInvokeHandler(command => {
      switch (command) {
        case 'load_git_snapshot':
          return {
            repoPath, repoRoot: repoPath, branch: 'main', branches: [],
            status: [{
              raw: `${partial ? 'MM' : ' M'} ${path}`, x: partial ? 'M' : ' ', y: 'M',
              path, type: 'modified', staged: partial, unstaged: true,
            }],
            stagedFiles: partial ? [path] : [], stagedDiff: '', fileStats: [], repositoryState: { hasCommits: true },
          }
        case 'load_git_commit_history':
        case 'load_git_file_stats': return []
        case 'load_git_file_diff': return { diff: 'file diff' }
        case 'save_git_commit_history':
        case 'ensure_git_project_profile': return null
        case 'commit_git_changes':
          if (partial) throw new Error(message)
          return { committed: false, command: 'git diff --cached', stdout: '', stderr: '', message }
        default: throw new Error(`Unexpected command: ${command}`)
      }
    })
    const wrapper = shallowMount(GitAssistantView, {
      global: { plugins: [createPinia(), i18n], stubs: { GitChangeExplorer: false, GitCommitAssistant: false } },
    })
    try {
      await flushPromises()
      const checkbox = () => wrapper.get<HTMLInputElement>('.file-row input[type="checkbox"]')
      await checkbox().setValue(true)
      await wrapper.get('.field-input').setValue('Keep title')
      await wrapper.get('.field-textarea').setValue('Keep body')
      await wrapper.get('.commit-submit-btn').trigger('click')
      await flushPromises()
      const dialog = wrapper.getComponent(GitCommandDialog)
      expect(dialog.props('message')).toBe(message)
      expect(dialog.props('running')).toBe(false)
      expect(dialog.props('success')).toBe(partial ? false : null)
      expect(dialog.props('nextActionLabel')).toBe('')
      expect(wrapper.get<HTMLInputElement>('.field-input').element.value).toBe('Keep title')
      expect(wrapper.get<HTMLTextAreaElement>('.field-textarea').element.value).toBe('Keep body')
      expect(checkbox().element.checked).toBe(true)
    } finally {
      wrapper.unmount()
    }
  })

  it('previews one file while generating and committing only the checked file', async () => {
    let finishListening!: () => void
    listenMock.mockImplementation(() => new Promise<() => void>(resolve => {
      finishListening = () => resolve(() => {})
    }))
    const repoPath = '/projects/example'
    localStorage.setItem('lumina.git.confirmSendPrompt', 'true')
    warnMock.mockImplementation(({ onPositiveClick }) => onPositiveClick())
    const checkedPath = 'docs/待确认/AMI 查询与操作反馈优化方案.html'
    localStorage.setItem(GIT_REPO_STORAGE_KEY, repoPath)
    const pinia = createPinia()
    useAiSettingsStore(pinia).$patch({
      defaultModelId: 'local',
      models: [{ id: 'local', name: 'Local', provider: 'ollama', model: 'local', baseUrl: 'http://localhost', enabled: true }],
    })
    const providerError = 'OpenAI compatible API error 400: invalid model ID'
    let generationError = providerError
    setTauriInvokeHandler(command => {
      switch (command) {
        case 'load_git_snapshot':
          return {
            repoPath, repoRoot: repoPath, branch: 'main', branches: [],
            status: [
              { raw: '?? ' + checkedPath, x: '?', y: '?', path: checkedPath, type: 'untracked', staged: false, unstaged: true },
              { raw: 'M  staged.ts', x: 'M', y: ' ', path: 'staged.ts', type: 'modified', staged: true, unstaged: false },
            ],
            stagedFiles: ['staged.ts'], stagedDiff: '', fileStats: [], repositoryState: { hasCommits: true },
          }
        case 'load_git_file_stats': return []
        case 'load_git_file_diff': return { diff: 'file diff' }
        case 'build_git_commit_prompt':
          return { prompt: 'selected changes', trace: { selectedFiles: [], rules: [], evidenceCount: 0 } }
        case 'generate_git_ai_analysis_from_prompt':
          if (generationError) throw generationError
          return { title: 'Update checked file', body: 'One change' }
        case 'commit_git_changes': return { committed: true, command: 'git commit', stdout: '', stderr: '', message: 'Committed' }
        case 'load_git_commit_history': return []
        case 'save_git_commit_history':
        case 'ensure_git_project_profile': return null
        default: throw new Error(`Unexpected command: ${command}`)
      }
    })
    const wrapper = shallowMount(GitAssistantView, {
      global: { plugins: [pinia, i18n], stubs: { GitChangeExplorer: false, GitCommitAssistant: false } },
    })
    try {
      await flushPromises()
      const rows = wrapper.findAll('.file-row')
      expect(rows).toHaveLength(2)
      expect(rows[0]!.get('.path-cell').text()).toBe(checkedPath)
      expect(rows[0]!.get('.extension-cell').text()).toBe('html')
      const generate = wrapper.get('.ai-gen-btn--initial')
      expect(generate.attributes('disabled')).toBeDefined()
      await rows[0]!.get('input[type="checkbox"]').setValue(true)
      await rows[1]!.trigger('click')
      await vi.waitFor(() => expect(invokeMock).toHaveBeenCalledWith('load_git_file_diff', {
        payload: { repoPath, filePath: 'staged.ts', staged: true },
      }))
      await generate.trigger('click')
      await flushPromises()
      expect(invokeMock).toHaveBeenCalledWith('build_git_commit_prompt', {
        payload: expect.objectContaining({ selectedFiles: [checkedPath] }),
      })
      expect(wrapper.get('.error-banner').text()).toContain(providerError)
      generationError = 'AI_GENERATION_CANCELLED'
      await generate.trigger('click')
      await flushPromises()
      expect(wrapper.find('.error-banner').exists()).toBe(false)
      generationError = ''
      await generate.trigger('click')
      await flushPromises()
      expect(wrapper.get<HTMLInputElement>('.field-input').element.value).toBe('Update checked file')
      await wrapper.get('.commit-submit-btn').trigger('click')
      await flushPromises()
      expect(invokeMock).not.toHaveBeenCalledWith('commit_git_changes', expect.anything())
      expect(wrapper.getComponent(GitCommandDialog).props('running')).toBe(true)
      finishListening()
      await flushPromises()
      expect(invokeMock).toHaveBeenCalledWith('commit_git_changes', {
        payload: { repoPath, title: 'Update checked file', body: 'One change', selectedFiles: [checkedPath] },
      })
      expect(wrapper.getComponent(GitCommandDialog).props('success')).toBe(true)
      expect(wrapper.getComponent(GitCommandDialog).props('nextActionLabel')).toBeTruthy()
      expect(wrapper.get<HTMLInputElement>('.field-input').element.value).toBe('')
      expect(wrapper.get<HTMLTextAreaElement>('.field-textarea').element.value).toBe('')
      expect(wrapper.get<HTMLInputElement>('.file-row input[type="checkbox"]').element.checked).toBe(false)
      expect(wrapper.get('.commit-submit-btn').attributes('disabled')).toBeDefined()
    } finally {
      wrapper.unmount()
    }
  })
})

function mountGeneration() {
  const pinia = createPinia()
  const ai = useAiSettingsStore(pinia)
  ai.$patch({
    defaultModelId: 'local',
    models: [{ id: 'local', name: 'Local', provider: 'ollama', model: 'local', baseUrl: 'http://localhost:11434', enabled: true }],
  })
  const repo = ref('/projects/A')
  const branch = ref('main')
  const selected = ref(['a.ts'])
  const error = vi.fn()
  const confirm = vi.fn<(title: string, content: string, positive: string) => Promise<boolean>>().mockResolvedValue(true)
  let state!: ReturnType<typeof useGitCommit>
  const wrapper = shallowMount(defineComponent({
    setup() {
      state = useGitCommit(
        () => repo.value, () => ({ branch: branch.value }),
        () => selected.value.map(path => ({ path, raw: 'M ' + path }) as GitAssistantFileView),
        () => [], error, vi.fn(), vi.fn(), vi.fn(), vi.fn(), vi.fn(), confirm,
      )
      return () => null
    },
  }), { global: { plugins: [pinia, i18n] } })
  return { state, ai, repo, branch, selected, error, confirm, wrapper }
}

describe('Git generation ownership', () => {
  it('previews locally by default, remembers disabling send and never calls a model on decline', async () => {
    const { state, confirm, wrapper } = mountGeneration()
    setTauriInvokeHandler(command => command === 'build_git_commit_prompt' ? { prompt: 'exact evidence' } : { title: 'sent', body: '' })
    try {
      expect(state.autoSendPromptToApi.value).toBe(false)
      await state.handleGenerateAiAnalysis()
      expect(state.promptDrawerOpen.value).toBe(true)
      expect(confirm).not.toHaveBeenCalled()
      state.autoSendPromptToApi.value = true
      confirm.mockResolvedValueOnce(false)
      await state.handleGenerateAiAnalysis()
      const content = confirm.mock.calls[0]?.[1] ?? ''
      for (const item of ['http://localhost:11434', '/projects/A', 'main', 'a.ts', 'exact evidence']) expect(content).toContain(item)
      expect(invokeMock.mock.calls.some(([cmd]) => cmd === 'generate_git_ai_analysis_from_prompt')).toBe(false)
      state.autoSendPromptToApi.value = false
    } finally { wrapper.unmount() }
    const next = mountGeneration()
    expect(next.state.autoSendPromptToApi.value).toBe(false)
    next.wrapper.unmount()
  })

  it('invalidates a pending consent when the model endpoint changes', async () => {
    const { state, ai, confirm, wrapper } = mountGeneration()
    state.autoSendPromptToApi.value = true
    let accept!: (value: boolean) => void
    confirm.mockImplementationOnce(() => new Promise<boolean>(resolve => { accept = resolve }))
    setTauriInvokeHandler(command => command === 'build_git_commit_prompt' ? { prompt: 'exact content' } : { title: 'sent', body: 'a' })
    try {
      const first = state.handleGenerateAiAnalysis()
      await flushPromises()
      ai.models[0]!.baseUrl = 'https://second.example/v1'
      expect(accept).toBeTypeOf('function')
      accept(true)
      await first
      expect(invokeMock.mock.calls.some(([cmd]) => cmd === 'generate_git_ai_analysis_from_prompt')).toBe(false)
      await state.handleGenerateAiAnalysis()
      expect(confirm.mock.calls[1]?.[1]).toContain('https://second.example/v1')
      expect(invokeMock.mock.calls.filter(([cmd]) => cmd === 'generate_git_ai_analysis_from_prompt')).toHaveLength(1)
    } finally { wrapper.unmount() }
  })

  it.each(['repo', 'repo round trip', 'branch', 'selection', 'model', 'draft', 'cancel', 'unmount'])('discards late results after %s changes', async reason => {
    const { state, ai, repo, branch, selected, wrapper } = mountGeneration()
    state.autoSendPromptToApi.value = true
    let finish!: (result: unknown) => void
    setTauriInvokeHandler(command => {
      if (command === 'build_git_commit_prompt') return { prompt: 'private A' }
      if (command === 'generate_git_ai_analysis_from_prompt') return new Promise(resolve => { finish = resolve })
      return []
    })
    try {
      const running = state.handleGenerateAiAnalysis()
      await flushPromises()
      expect(finish).toBeTypeOf('function')
      if (reason === 'repo') {
        repo.value = '/projects/B'
        selected.value = ['b.ts', 'c.ts']
        state.commitTitle.value = 'B draft'
      }
      if (reason === 'repo round trip') {
        const original = repo.value
        repo.value = '/projects/B'
        repo.value = original
      }
      if (reason === 'branch') { branch.value = 'other'; branch.value = 'main' }
      if (reason === 'selection') selected.value = ['b.ts']
      if (reason === 'model') ai.models[0]!.baseUrl = 'https://changed.example'
      if (reason === 'draft') state.commitBody.value = 'manual'
      if (reason === 'cancel') await state.handleCancelAiAnalysis()
      if (reason === 'unmount') wrapper.unmount()
      finish({ title: 'A response', body: 'from A' })
      await running
      expect(state.commitTitle.value).toBe(reason === 'repo' ? 'B draft' : '')
      expect(state.commitBody.value).toBe(reason === 'draft' ? 'manual' : '')
      expect(state.promptDrawerOpen.value).toBe(false)
      expect(state.promptPreview.value).toBeNull()
      expect(invokeMock.mock.calls.some(([name]) => name === 'save_git_commit_history')).toBe(false)
    } finally {
      if (reason !== 'unmount') wrapper.unmount()
    }
  })

  it('does not start model calls from stale previews or let old history replace new history', async () => {
    const { state, repo, wrapper } = mountGeneration()
    state.autoSendPromptToApi.value = true
    let finish!: (result: unknown) => void
    let history!: (result: unknown) => void
    setTauriInvokeHandler((command, args) => {
      if (command === 'build_git_commit_prompt') return new Promise(resolve => { finish = resolve })
      if (command === 'generate_git_ai_analysis_from_prompt') return { title: 'A response', body: 'A body' }
      if (command === 'load_git_commit_history') return args?.repoPath === '/projects/A'
        ? new Promise(resolve => { history = resolve }) : [{ title: 'B' }]
      return []
    })
    try {
      const first = state.loadCommitMessageHistory()
      const preview = state.handleGenerateAiAnalysis()
      await flushPromises()
      repo.value = '/projects/B'
      await state.loadCommitMessageHistory()
      history([{ title: 'A' }])
      finish({ prompt: 'from A' })
      await Promise.all([first, preview])
      expect(state.commitMessageHistory.value.map(row => row.title)).toEqual(['B'])
      expect(state.promptPreview.value).toBeNull()
      expect(invokeMock.mock.calls.some(([name]) => name === 'generate_git_ai_analysis_from_prompt')).toBe(false)
    } finally { wrapper.unmount() }
  })
})

describe('Git command progress', () => {
  it('shows activity while progress is unknown and switches to actual percent when available', async () => {
    const wrapper = shallowMount(GitCommandDialog, {
      global: { plugins: [i18n] },
      props: {
        visible: true, title: 'Commit', repoPath: '/projects/example', phase: 'Validating files',
        running: true, success: null, command: '', activeCommand: '', stdout: '', stderr: '',
        message: '', suggestion: '', startedAt: Date.now(), finishedAt: null,
        progressPercent: null, progressPhase: '', transfer: '', nextActionLabel: '', closeLabel: 'Close',
      },
    })
    try {
      const bar = wrapper.get('[role="progressbar"]')
      expect(bar.attributes('aria-valuenow')).toBeUndefined()
      expect(bar.get('.progress-bar').classes()).toContain('indeterminate')
      expect(wrapper.get('[role="status"]').text()).toBe('Validating files')

      await wrapper.setProps({ progressPhase: 'Receiving objects', progressPercent: 42 })
      expect(bar.attributes('aria-valuenow')).toBe('42')
      expect(bar.get('.progress-bar').classes()).not.toContain('indeterminate')
      expect(wrapper.get('[role="status"]').text()).toBe('Receiving objects')
    } finally {
      wrapper.unmount()
    }
  })
})

describe('Model connection consent', () => {
  it('shows the exact connection destination and rejects nonlocal HTTP and credentials in the URL', () => {
    const model: AiModelConfig = {
      id: 'x', name: 'Test', provider: 'openai-compatible', baseUrl: 'https://api.openai.com/v1/',
      model: 'org/model', enabled: true,
    }
    expect(modelDestination(model, true)).toBe('https://api.openai.com/v1/models/org%2Fmodel')
    expect(modelDestination(model)).toBe('https://api.openai.com/v1/chat/completions')
    for (const baseUrl of ['http://remote.example', 'http://localhost.example', 'https://a@remote.example', 'https://remote.example/?key=test', 'https://remote.example/#fragment']) {
      expect(modelDestination({ ...model, baseUrl }, true)).toBeNull()
    }
    for (const host of ['localhost', '[::1]', '127.0.0.1']) {
      expect(modelDestination({ ...model, provider: 'ollama', baseUrl: 'http://' + host }, true)).toBe('http://' + host + '/api/tags')
    }
  })

  it('saves a password separately and excludes it from settings and test requests', async () => {
    warnMock.mockReset()
    const pinia = createPinia()
    const ai = useAiSettingsStore(pinia)
    ai.$patch({ ready: true, models: [{
      id: 'x', name: 'Test', provider: 'openai-compatible', model: 'test',
      baseUrl: 'https://example.invalid/v1', enabled: true,
    }] })
    setTauriInvokeHandler(() => 'ok')
    const wrapper = shallowMount(ModelSettingsPanel, { global: { plugins: [pinia, i18n] } })
    try {
      await wrapper.get('button[aria-expanded]').trigger('click')
      const input = wrapper.get('input[type="password"]')
      await input.setValue('synthetic-key')
      expect(invokeMock).not.toHaveBeenCalled()
      await wrapper.get('form').trigger('submit')
      await flushPromises()
      expect(invokeMock.mock.calls[0]).toEqual(['set_model_secret', {
        id: 'x', provider: 'openai-compatible', baseUrl: 'https://example.invalid/v1', secret: 'synthetic-key',
      }])
      expect((input.element as HTMLInputElement).value).toBe('')
      expect(ai.models[0]?.hasApiKey).toBe(true)
      expect(JSON.stringify(ai.$state)).not.toContain('synthetic-key')
      await ai.persist()
      expect(JSON.stringify(invokeMock.mock.calls.slice(1))).not.toContain('synthetic-key')
      await wrapper.get('form .danger').trigger('click')
      expect(invokeMock).toHaveBeenCalledTimes(2)
      await warnMock.mock.calls.at(-1)![0].onPositiveClick()
      expect(ai.models[0]?.hasApiKey).toBe(false)
      expect(invokeMock.mock.calls.at(-1)?.[1]?.secret).toBeNull()
    } finally { wrapper.unmount() }
  })

  it('never tests a changed endpoint on the earlier confirmation', async () => {
    warnMock.mockReset()
    const pinia = createPinia()
    const ai = useAiSettingsStore(pinia)
    ai.$patch({ ready: true, models: [{
      id: 'x', name: 'Test', provider: 'openai-compatible', model: 'test',
      baseUrl: 'https://first.example/v1', hasApiKey: true, enabled: true,
    }] })
    setTauriInvokeHandler(() => 'ok')
    const wrapper = shallowMount(ModelSettingsPanel, { global: { plugins: [pinia, i18n] } })
    const panel = wrapper.vm as unknown as { testModel(model: AiModelConfig): void }
    try {
      const model = ai.models[0]!
      panel.testModel(model)
      const dialog = warnMock.mock.calls[0]![0]
      expect(dialog.content).toContain('https://first.example/v1/models')
      expect(dialog.content).not.toContain('apiKey')
      expect(invokeMock).not.toHaveBeenCalled()
      model.baseUrl = 'https://second.example/v1'
      await dialog.onPositiveClick()
      expect(invokeMock).not.toHaveBeenCalled()
      panel.testModel(model)
      await warnMock.mock.calls[1]![0].onPositiveClick()
      expect(invokeMock).toHaveBeenCalledTimes(1)
      expect(invokeMock.mock.calls[0]?.[0]).toBe('test_ai_model_connection')
    } finally { wrapper.unmount() }
  })
})
