import { describe, expect, it, vi } from 'vitest'
import { shallowMount, flushPromises } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { errorMessage, reportError } from '../app-error-service'
import * as diagnostics from '../app-error-service'
import { useUpdaterStore } from '@/stores/updater'
import AboutSettingsPanel from '@/components/settings/panels/AboutSettingsPanel.vue'
import StorageSettingsPanel from '@/components/settings/panels/StorageSettingsPanel.vue'
import AgentStoragePanel from '@/components/settings/panels/AgentStoragePanel.vue'
import NetworkSettingsPanel from '@/components/settings/panels/NetworkSettingsPanel.vue'
import { allowBackgroundRequest } from '@/services/background-network'
import { useStorageStore } from '@/stores/storage'
import ModelSettingsPanel from '@/components/settings/panels/ModelSettingsPanel.vue'
import { useAiSettingsStore } from '@/stores/ai-settings'
import { NInput } from 'naive-ui'
import { i18n } from '@/i18n'
import DevDockCommandConfigDrawer from '@/views/devdock/components/DevDockCommandConfigDrawer.vue'
import DevDockView from '@/views/devdock/DevDockView.vue'
import DevDockPortModal from '@/views/devdock/components/DevDockPortModal.vue'
import { invokeMock, setTauriInvokeHandler } from '@/test/setup'
import { loadCodexProjects, loadCodexReportSessions } from '../codex-report-service'
import { exitAfterStoppingProcesses, loadProjectProcessLogs, type ProjectProcessLogs } from '../project/project-service'

describe('partial report IPC', () => {
  it('returns usable data and exposes source warnings', async () => {
    const onWarnings = vi.fn()
    setTauriInvokeHandler(() => ({ data: [], warnings: ['OpenCode unavailable'] }))
    expect(await loadCodexProjects(onWarnings)).toEqual([])
    expect(onWarnings).toHaveBeenCalledWith(['OpenCode unavailable'])
    expect(await loadCodexReportSessions({ from: '2026-07-01', to: '2026-07-02' }, onWarnings)).toEqual([])
  })
})

describe('versioned process logs', () => {
  it('keeps the same lines when unchanged and requests a full snapshot for another process', async () => {
    const lines = [{ stream: 'stdout' as const, text: 'same', timestamp: 1 }]
    const previous = { revision: 'version-1', process: { id: 'a' }, lines } as ProjectProcessLogs
    const request = vi.fn((_cmd: string, args?: Record<string, unknown>) => ({ revision: 'version-1', process: { id: args?.processId }, lines: args?.previousRevision ? null : lines }))
    setTauriInvokeHandler(request)
    expect((await loadProjectProcessLogs('a', previous)).lines).toBe(lines)
    expect(request.mock.calls[0]?.[1]?.previousRevision).toBe('version-1')
    await loadProjectProcessLogs('b', previous)
    expect(request.mock.calls[1]?.[1]?.previousRevision).toBeNull()
  })
})

const { confirmPort, feedback } = vi.hoisted(() => ({
  confirmPort: vi.fn(),
  feedback: { success: vi.fn(), warning: vi.fn(), error: vi.fn() },
}))
vi.mock('naive-ui', async load => ({
  ...await load<typeof import('naive-ui')>(),
  useDialog: () => ({ warning: confirmPort }),
  useMessage: () => feedback,
}))

const processRow = (pid: number) => ({
  pid, name: 'fixture-' + pid, instanceId: 'instance-' + pid, protocol: 'TCP',
  localAddress: '127.0.0.1:3000', state: 'LISTENING', managedProcessId: null, isDevdockManaged: false,
})
function portModal() {
  confirmPort.mockClear()
  Object.values(feedback).forEach(mock => mock.mockClear())
  return shallowMount(DevDockPortModal, {
    props: { show: true, initialPort: 3000 },
    global: { renderStubDefaultSlot: true, plugins: [createPinia(), i18n], stubs: { Icon: true } },
  })
}

describe('application language', () => {
  it('keeps English and Chinese keys and placeholders aligned', () => {
    function terms(value: unknown, prefix = ''): [string, string][] {
      if (typeof value === 'string') return [[prefix, value]]
      return Object.entries(value as Record<string, unknown>).flatMap(([key, child]) => terms(child, prefix + '.' + key))
    }
    const english = new Map(terms(i18n.global.getLocaleMessage('en-US')))
    const chinese = new Map(terms(i18n.global.getLocaleMessage('zh-CN')))
    const slots = (text: string) => [...new Set(text.match(/\{[\w.]+\}/g))].sort()
    expect([...english.keys()].sort()).toEqual([...chinese.keys()].sort())
    for (const [key, text] of english) {
      expect(text, key).not.toMatch(/\p{Script=Han}/u)
      expect(slots(text), key).toEqual(slots(chinese.get(key)!))
    }
  })
})

describe('retired skills integration', () => {
  it('ignores old catalog consent and exposes only the independent update check', async () => {
    localStorage.setItem('lumina.network.v1.registry', '["https://old.invalid/catalog"]')
    const wrapper = shallowMount(NetworkSettingsPanel, { global: { plugins: [i18n] } })
    try {
      const options = wrapper.findAll('input[type="checkbox"]')
      expect(options).toHaveLength(1)
      expect(wrapper.text()).toContain(i18n.global.t('settings.network.updates'))
      expect(allowBackgroundRequest('updates')).toBe(false)
      await options[0]!.setValue(true)
      expect(allowBackgroundRequest('updates')).toBe(true)
      await options[0]!.setValue(false)
      expect(allowBackgroundRequest('updates')).toBe(false)
      expect(invokeMock).not.toHaveBeenCalled()
    } finally { wrapper.unmount() }
  })

  it('opens a scanned agent folder on demand through the storage command', async () => {
    const path = '/fixture/agent'
    setTauriInvokeHandler(cmd => {
      if (cmd === 'scan_agent_storage') return {
        totalBytes: 1, caches: [],
        agents: [{ id: 'sample', label: 'Sample', totalBytes: 1, locations: [
          { kind: 'home', path, bytes: 1, largestChildren: [] },
        ] }],
      }
      if (cmd !== 'open_agent_storage_folder') throw new Error(cmd)
    })
    const wrapper = shallowMount(AgentStoragePanel, {
      global: { plugins: [i18n], stubs: { Icon: true, Button: { template: '<button><slot /></button>' } } },
    })
    try {
      expect(invokeMock).not.toHaveBeenCalled()
      await wrapper.get('.agent-storage__header button').trigger('click')
      await flushPromises()
      await wrapper.get('.agent-storage__location-path button').trigger('click')
      expect(invokeMock.mock.calls.map(([cmd]) => cmd)).toEqual(['scan_agent_storage', 'open_agent_storage_folder'])
      expect(invokeMock).toHaveBeenLastCalledWith('open_agent_storage_folder', { path })
    } finally { wrapper.unmount() }
  })

  it('offers cleanup only for active storage categories', () => {
    const pinia = createPinia()
    useStorageStore(pinia).initialized = true
    const wrapper = shallowMount(StorageSettingsPanel, { global: { plugins: [pinia, i18n], stubs: { Icon: true } } })
    try {
      expect(wrapper.findAll('.data-scope option').map(option => option.attributes('value')))
        .toEqual(['expired', 'accounts', 'reviews', 'legacyModels'])
    } finally { wrapper.unmount() }
  })
})

describe('port inspector targets', () => {
  it('uses the UI language for port warnings and target errors, keeping process names', async () => {
    const old = i18n.global.locale.value
    i18n.global.locale.value = 'en-US'
    setTauriInvokeHandler(command => {
      if (command === 'find_processes_by_port') return [{ ...processRow(11), name: '中文进程' }, processRow(22)]
      throw new Error('TARGET_CHANGED: 进程已变化')
    })
    const wrapper = portModal()
    try {
      await flushPromises()
      wrapper.get('.summary-actions').findAllComponents({ name: 'WorkbenchButton' })[1]!.vm.$emit('click')
      const dialog = confirmPort.mock.calls[0]![0]
      expect(dialog.content).toContain('Stop 中文进程 (PID 11)')
      await dialog.onPositiveClick()
      expect(feedback.error.mock.calls[0]?.[0]).toContain('Target changed')
      expect(feedback.error.mock.calls[0]?.[0]).not.toContain('进程已变化')
    } finally {
      wrapper.unmount()
      i18n.global.locale.value = old
    }
  })
  it('ignores out-of-order scans, invalid suffixes and responses from a closed window', async () => {
    const reads: Array<(rows: unknown[]) => void> = []
    setTauriInvokeHandler(() => new Promise<unknown[]>(resolve => reads.push(resolve)))
    const wrapper = portModal()
    try {
      await flushPromises()
      await wrapper.findAll('.port-chip').find(button => button.text() === '5173')!.trigger('click')
      reads[1]!([processRow(20)])
      await flushPromises()
      reads[0]!([processRow(10)])
      await flushPromises()
      expect(wrapper.get('.process-name').text()).toBe('fixture-20')
      const input = wrapper.getComponent(NInput)
      input.vm.$emit('update:value', '8080invalid')
      input.vm.$emit('keydown', new KeyboardEvent('keydown', { key: 'Enter' }))
      expect(feedback.warning).toHaveBeenCalledOnce()
      await flushPromises()
      expect(reads).toHaveLength(2)
      expect(wrapper.find('.process-name').exists()).toBe(false)
      await wrapper.findAll('.port-chip')[0]!.trigger('click')
      await wrapper.setProps({ show: false })
      await wrapper.setProps({ show: true })
      reads[2]!([processRow(30)])
      await flushPromises()
      expect(wrapper.find('.process-name').exists()).toBe(false)
    } finally { wrapper.unmount() }
  })

  it.each(['input', 'reopen'])('discards a pending port confirmation after %s', async change => {
    setTauriInvokeHandler(command => command === 'find_processes_by_port' ? [processRow(11), processRow(22)] : true)
    const wrapper = portModal()
    try {
      await flushPromises()
      await wrapper.get('.summary-actions').findAllComponents({ name: 'WorkbenchButton' })[1]!.vm.$emit('click')
      const dialog = confirmPort.mock.calls[0]![0]
      expect(dialog.content).toContain('3000')
      if (change === 'reopen') {
        await wrapper.setProps({ show: false })
        await wrapper.setProps({ show: true })
        await flushPromises()
        expect(wrapper.get('.process-name').text()).toBe('fixture-11')
      } else {
        wrapper.getComponent(NInput).vm.$emit('update:value', '9000')
      }
      await dialog.onPositiveClick()
      expect(invokeMock.mock.calls.filter(([cmd]) => cmd === 'kill_process_by_pid')).toHaveLength(0)
    } finally { wrapper.unmount() }
  })

  it('refreshes changed targets without ever applying old consent to the new instance', async () => {
    let reads = 0
    setTauriInvokeHandler(command => {
      if (command === 'find_processes_by_port') return reads++ ? [processRow(33)] : [processRow(11), processRow(22)]
      throw new Error('TARGET_CHANGED: instance changed')
    })
    const wrapper = portModal()
    try {
      await flushPromises()
      wrapper.get('.summary-actions').findAllComponents({ name: 'WorkbenchButton' })[1]!.vm.$emit('click')
      const confirm = confirmPort.mock.calls[0]![0].onPositiveClick
      await confirm()
      await flushPromises()
      expect(wrapper.get('.process-name').text()).toBe('fixture-33')
      expect(feedback.error).toHaveBeenCalledOnce()
      await confirm()
      expect(invokeMock.mock.calls.filter(([cmd]) => cmd === 'kill_process_by_pid')).toHaveLength(2)
    } finally { wrapper.unmount() }
  })

  it.each([0, 1, 2])('reports actual batch outcomes with %i successful targets', async successes => {
    const rows = [processRow(11), processRow(22)]
    let stopped = 0
    setTauriInvokeHandler(command => {
      if (command === 'find_processes_by_port') return rows.slice(stopped)
      if (stopped >= successes) throw new Error('target changed')
      stopped++
      return true
    })
    const wrapper = portModal()
    try {
      await flushPromises()
      wrapper.get('.summary-actions').findAllComponents({ name: 'WorkbenchButton' })[1]!.vm.$emit('click')
      await confirmPort.mock.calls[0]![0].onPositiveClick()
      await flushPromises()
      const calls = invokeMock.mock.calls.filter(([cmd]) => cmd === 'kill_process_by_pid')
      expect(calls).toHaveLength(2)
      expect(calls[0]?.[1]).toMatchObject({ target: { port: 3000, pid: 11, instanceId: 'instance-11' } })
      expect(wrapper.emitted('processKilled')?.length ?? 0).toBe(successes)
      expect(feedback.success).toHaveBeenCalledTimes(successes === 2 ? 1 : 0)
      if (successes < 2) {
        const report = successes ? feedback.warning : feedback.error
        expect(report.mock.calls[0]?.[0]).toContain('22')
        expect(report.mock.calls[0]?.[0]).toContain('target changed')
        expect(wrapper.findAll('.process-name')).toHaveLength(2 - successes)
      }
    } finally { wrapper.unmount() }
  })

  it('distinguishes a failed query from a free port and locks targets without an identity', async () => {
    setTauriInvokeHandler(() => { throw new Error('tool unavailable') })
    const wrapper = portModal()
    try {
      await flushPromises()
      expect(wrapper.find('.is-unknown-state').exists()).toBe(true)
      expect(wrapper.find('.is-free-state').exists()).toBe(false)
      setTauriInvokeHandler(() => [{ ...processRow(11), instanceId: null }, processRow(22)])
      await wrapper.findAll('.port-chip')[0]!.trigger('click')
      await flushPromises()
      const buttons = wrapper.get('.summary-actions').findAllComponents({ name: 'WorkbenchButton' })
      expect(buttons[1]!.props('disabled')).toBe(true)
      buttons[1]!.vm.$emit('click')
      expect(confirmPort).not.toHaveBeenCalled()
    } finally { wrapper.unmount() }
  })
})

describe('DevDock launch reservations', () => {
  it('reviews reruns against the current executable, directory and revision before starting', async () => {
    confirmPort.mockClear()
    const command = { id: 'package:dev', executor: 'package-script', name: 'dev', commandPreview: 'npm run dev → next', workingDirectory: '/p/web', configRevision: 'v2' }
    setTauriInvokeHandler(cmd => {
      if (cmd === 'load_project_manifest') return { commands: [command] }
      if (cmd === 'start_project_command') return { id: 'test' }
      return []
    })
    const wrapper = shallowMount(DevDockView, { global: { plugins: [createPinia(), i18n], stubs: { Icon: true } } })
    try {
      await flushPromises()
      const vm = wrapper.vm as unknown as { startHistoryCommand(item: object): Promise<void> }
      const item = { projectPath: '/p', commandId: 'package:dev', commandPreview: 'old script', executor: 'package-script', workingDirectory: 'old-dir' }
      const starts = () => invokeMock.mock.calls.filter(([cmd]) => cmd === 'start_project_command')
      await vm.startHistoryCommand(item)
      expect(starts()).toHaveLength(0)
      expect(confirmPort).toHaveBeenCalledOnce()
      const dialog = confirmPort.mock.calls[0]![0]
      expect(dialog.content).toContain('old script')
      expect(dialog.content).toContain('/p/web')
      expect(dialog.content).toContain('npm run dev → next')
      dialog.onNegativeClick?.()
      expect(starts()).toHaveLength(0)
      await vm.startHistoryCommand({ ...item, configRevision: 'v1' })
      await confirmPort.mock.calls.at(-1)![0].onPositiveClick()
      expect(starts()[0]?.[1]).toMatchObject({ payload: { commandId: 'package:dev', expectedRevision: 'v2' } })
      await vm.startHistoryCommand({ ...item, configRevision: 'v2' })
      expect(starts()).toHaveLength(2)
      expect(confirmPort).toHaveBeenCalledTimes(2)
    } finally { wrapper.unmount() }
  })

  it('never destroys a window when stopping fails and releases exit mode if destruction fails', async () => {
    setTauriInvokeHandler(() => { throw new Error('stop failed') })
    const destroy = vi.fn(async () => { throw new Error('window still open') })
    await expect(exitAfterStoppingProcesses(destroy)).rejects.toThrow('stop failed')
    expect(destroy).not.toHaveBeenCalled()
    setTauriInvokeHandler(() => [])
    await expect(exitAfterStoppingProcesses(destroy)).rejects.toThrow('window still open')
    expect(invokeMock).toHaveBeenCalledWith('stop_all_project_processes', { forExit: true })
    expect(invokeMock.mock.calls.at(-1)?.[0]).toBe('cancel_project_process_exit')
    expect(destroy).toHaveBeenCalledOnce()
  })

  it('suppresses duplicate starts until completion and releases the key on error', async () => {
    const starts: Array<(reason: Error) => void> = []
    setTauriInvokeHandler(command => {
      if (command === 'start_project_command') {
        return new Promise((_resolve, reject) => starts.push(reject))
      }
      return []
    })
    const wrapper = shallowMount(DevDockView, {
      global: { plugins: [createPinia(), i18n], stubs: { Icon: true } },
    })
    try {
      await flushPromises()
      const vm = wrapper.vm as unknown as {
        startProjectCommand(payload: { projectPath: string, commandId: string }): Promise<void>
      }
      const payload = { projectPath: 'sample', commandId: 'package:dev' }
      const first = vm.startProjectCommand(payload)
      const second = vm.startProjectCommand(payload)
      await flushPromises()
      expect(starts).toHaveLength(1)
      starts[0]!(new Error('simulated spawn failure'))
      await Promise.all([first, second])
      const retry = vm.startProjectCommand(payload)
      await flushPromises()
      expect(starts).toHaveLength(2)
      starts[1]!(new Error('simulated spawn failure'))
      await retry
    } finally { wrapper.unmount() }
  })
})

describe('DevDock project configuration revisions', () => {
  function drawer() {
    return shallowMount(DevDockCommandConfigDrawer, {
      props: { show: true, projectPath: 'a', candidates: [], projectCommands: [] },
      global: { renderStubDefaultSlot: true, plugins: [i18n], stubs: { Icon: true } },
    })
  }
  const snapshot = (name: string) => ({
    revision: 'rev-' + name,
    config: { schemaVersion: 2, name, runtimes: {}, environment: {}, commands: [], defaults: {}, types: [], commandOverrides: {} },
  })

  it('keeps a failed load read-only and never saves an earlier project into the next one', async () => {
    let finish: (value: unknown) => void = () => {}
    setTauriInvokeHandler((command, args) => {
      if (command === 'load_project_config' && args?.projectPath === 'a') return new Promise(resolve => { finish = resolve })
      if (command === 'load_project_config' && args?.projectPath === 'b') return snapshot('b')
      throw new Error('CONFIG_RECOVERY_REQUIRED: project.json.bak')
    })
    const wrapper = drawer()
    try {
      await flushPromises()
      await wrapper.setProps({ projectPath: 'b' })
      await flushPromises()
      finish(snapshot('a'))
      await flushPromises()
      expect((wrapper.get('input').element as HTMLInputElement).value).toBe('b')
      await wrapper.setProps({ projectPath: 'c' })
      await flushPromises()
      expect(wrapper.get('.config-error').text()).toContain('project.json.bak')
      expect(wrapper.get('button.primary').attributes('disabled')).toBeDefined()
      expect((wrapper.get('input').element as HTMLInputElement).value).toBe('')
    } finally { wrapper.unmount() }
  })

  it('sends the original revision, blocks duplicate saves and retains the draft on conflict', async () => {
    setTauriInvokeHandler(command => {
      if (command === 'load_project_config') return snapshot('a')
      if (command === 'save_project_config_command') throw new Error('CONFIG_CONFLICT: reload')
    })
    const wrapper = drawer()
    try {
      await flushPromises()
      await wrapper.get('input').setValue('draft')
      await Promise.all([wrapper.get('button.primary').trigger('click'), wrapper.get('button.primary').trigger('click')])
      await flushPromises()
      const writes = invokeMock.mock.calls.filter(([cmd]) => cmd === 'save_project_config_command')
      expect(writes).toHaveLength(1)
      expect(writes[0]?.[1]).toMatchObject({ projectPath: 'a', expectedRevision: 'rev-a', config: { name: 'draft' } })
      expect(wrapper.get('.config-error').text()).toContain('CONFIG_CONFLICT')
      expect((wrapper.get('input').element as HTMLInputElement).value).toBe('draft')
      expect(wrapper.emitted('saved')).toBeUndefined()
    } finally { wrapper.unmount() }
  })

  it('drops a pending validation after a project switch', async () => {
    let finish!: () => void
    setTauriInvokeHandler((cmd, args) => {
      if (cmd === 'load_project_config') return snapshot(String(args?.projectPath))
      if (cmd === 'validate_project_config') return new Promise<void>(resolve => { finish = resolve })
    })
    const wrapper = drawer()
    try {
      await flushPromises()
      await wrapper.get('button.primary').trigger('click')
      await wrapper.setProps({ projectPath: 'b' })
      finish()
      await flushPromises()
      expect(invokeMock.mock.calls.some(([cmd]) => cmd === 'save_project_config_command')).toBe(false)
      expect(wrapper.emitted('saved')).toBeUndefined()
    } finally { wrapper.unmount() }
  })
})

describe('storage cleanup consent', () => {
  it('uses the native cutoff for automatic cleanup even when renderer settings are stale', async () => {
    const store = useStorageStore(createPinia())
    const key = 'lumina.git.commitMessageHistory'
    localStorage.setItem(key, JSON.stringify([{ createdAt: 99 }, { createdAt: 101 }]))
    setTauriInvokeHandler(cmd => {
      if (cmd === 'get_storage_overview') return { totalBytes: 5 }
      if (cmd === 'run_storage_cleanup') return { performed: true, cutoff: 100, failures: [], reclaimedBytes: 0 }
      throw new Error(cmd)
    })
    await store.runCleanup(false)
    expect(JSON.parse(localStorage.getItem(key)!)).toEqual([{ createdAt: 101 }])
  })

  it.each(['cancel', 'confirm', 'stale', 'partial'])('previews the expiry scope before any mutation (%s)', async outcome => {
    const pinia = createPinia()
    const store = useStorageStore(pinia)
    store.initialized = true
    const localKey = 'lumina.git.commitMessageHistory'
    localStorage.setItem(localKey, JSON.stringify([{ createdAt: 1 }, { createdAt: Date.now() }]))
    localStorage.setItem('lumina.ai.settings.v1', 'preserve')
    confirmPort.mockReset()
    Object.values(feedback).forEach(mock => mock.mockClear())
    setTauriInvokeHandler((cmd, args) => {
      if (cmd === 'preview_storage_cleanup') {
        expect(args?.scope).toBe('expired')
        return { token: 'synthetic-preview', scope: 'expired', cutoff: 100, counts: { git: 2, logs: 1 } }
      }
      if (cmd === 'get_storage_overview') return { totalBytes: 10 }
      if (cmd === 'run_storage_cleanup') {
        expect(args?.token).toBe('synthetic-preview')
        return { performed: true, deletedRecords: 2, deletedFiles: 1, reclaimedBytes: 0, failures: outcome === 'partial' ? ['logs'] : [] }
      }
      throw new Error(cmd)
    })
    const wrapper = shallowMount(StorageSettingsPanel, { global: { plugins: [pinia, i18n] } })
    try {
      const panel = wrapper.vm as unknown as { cleanNow(): Promise<void> }
      await panel.cleanNow()
      expect(invokeMock.mock.calls.map(([cmd]) => cmd)).toEqual(['preview_storage_cleanup'])
      const dialog = confirmPort.mock.calls[0]![0]
      expect(dialog.content).toContain('2')
      expect(dialog.content).not.toContain('preserve')
      if (outcome === 'cancel') {
        dialog.onNegativeClick?.()
        expect(invokeMock).toHaveBeenCalledTimes(1)
        expect(JSON.parse(localStorage.getItem(localKey)!)).toHaveLength(2)
      } else if (outcome === 'stale') {
        localStorage.setItem(localKey, '[]')
        await dialog.onPositiveClick()
        expect(invokeMock).toHaveBeenCalledTimes(1)
        expect(feedback.error).toHaveBeenCalled()
      } else {
        await dialog.onPositiveClick()
        expect(JSON.parse(localStorage.getItem(localKey)!)).toHaveLength(1)
        expect(feedback.success).toHaveBeenCalledTimes(outcome === 'confirm' ? 1 : 0)
        expect(feedback.warning).toHaveBeenCalledTimes(outcome === 'partial' ? 1 : 0)
      }
      expect(localStorage.getItem('lumina.ai.settings.v1')).toBe('preserve')
    } finally { wrapper.unmount() }
  })
})

const updater = vi.hoisted(() => ({ check: vi.fn(), relaunch: vi.fn() }))
vi.mock('@tauri-apps/api/app', () => ({ getVersion: () => invokeMock('plugin:app|version') }))
vi.mock('@tauri-apps/plugin-updater', () => ({ check: updater.check }))
vi.mock('@tauri-apps/plugin-process', () => ({ relaunch: updater.relaunch }))

describe('release checks', () => {
  it.each([
    ['Could not fetch a valid release JSON from the remote', 'noManifest'],
    ['status code 404', 'noManifest'],
    ['None of the fallback platforms were found in the response platforms object', 'unsupported'],
    ['Unsupported OS', 'unsupported'],
    ['offline', 'failed'],
    ['request timed out', 'failed'],
  ])('does not announce success or advance the successful check on %s', async (reason, result) => {
    const pinia = createPinia()
    const store = useUpdaterStore(pinia)
    setTauriInvokeHandler(() => '1.6.3')
    updater.check.mockReset().mockRejectedValue(Error(reason))
    feedback.success.mockClear()
    feedback.error.mockClear()
    const wrapper = shallowMount(AboutSettingsPanel, { global: { plugins: [pinia, i18n] } })
    try {
      await wrapper.get('.check-update-button').trigger('click')
      await flushPromises()
      expect(feedback.success).not.toHaveBeenCalled()
      expect(feedback.error).toHaveBeenCalledOnce()
      expect(store.checkStatus).toBe(result)
      expect(store.lastCheckTime).toBeNull()
    } finally { wrapper.unmount() }
  })

  it('keeps the version unknown when the application cannot provide one', async () => {
    setTauriInvokeHandler(() => { throw Error('unavailable') })
    updater.check.mockReset().mockResolvedValue(null)
    const store = useUpdaterStore(createPinia())
    await store.checkForUpdates({ silent: true })
    expect(store.currentVersion).toBe('')
    expect(store.checkStatus).toBe('versionUnavailable')
    expect(store.lastCheckTime).toBeNull()
    expect(updater.check).not.toHaveBeenCalled()
  })

  it('accepts a valid empty result, keeps the successful timestamp on later errors and ignores duplicate checks', async () => {
    const store = useUpdaterStore(createPinia())
    setTauriInvokeHandler(() => '1.6.3')
    updater.check.mockReset().mockResolvedValueOnce(null).mockRejectedValueOnce(Error('offline'))
    const first = store.checkForUpdates()
    expect(store.checkStatus).toBe('checking')
    expect(await store.checkForUpdates()).toBe('checking')
    expect(await first).toBe('latest')
    const success = store.lastCheckTime
    expect(success).toBeInstanceOf(Date)
    expect(await store.checkForUpdates({ silent: true })).toBe('failed')
    expect(store.lastCheckTime).toBe(success)
    expect(updater.check).toHaveBeenCalledTimes(2)
  })
})

describe('managed update installation', () => {
  async function checked(services: string[] = [], fail?: string) {
    const store = useUpdaterStore(createPinia())
    updater.check.mockReset().mockResolvedValue({
      rid: 17, available: true, version: '2.0.0', close: vi.fn(), downloadAndInstall: vi.fn(),
    })
    updater.relaunch.mockReset()
    setTauriInvokeHandler((cmd, args) => {
      if (cmd === 'download_project_update') {
        const progress = args?.progress as { onmessage: (data: unknown) => void }
        progress.onmessage({ downloaded: 3, total: 10 })
        if (fail === 'signature') throw Error('signature')
        return { rid: 21, services: services.map(id => ({ id, project: 'fixture', command: id, pid: 20 })) }
      }
      if (cmd === 'install_project_update' && fail) throw Error(fail)
      if (cmd === 'plugin:app|version') return '1.6.3'
      return null
    })
    expect(await store.checkForUpdates()).toBe('available')
    return store
  }

  it('downloads without stopping, asks for saved work even with no managed services and permits cancel', async () => {
    const store = await checked()
    await store.downloadUpdate()
    expect(store.awaitingConfirmation).toBe(true)
    expect(store.downloadProgress).toBe(100)
    expect(store.isReadyToRelaunch).toBe(false)
    await store.installUpdate(false)
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === 'install_project_update')).toBe(false)
    await store.closeModal()
    expect(invokeMock).toHaveBeenCalledWith('discard_project_update', { rid: 21 })
    expect(store.awaitingConfirmation).toBe(false)
    await store.installUpdate(true)
    expect(updater.relaunch).not.toHaveBeenCalled()
  })

  it('binds one install to the reviewed service list and retries relaunch without installing twice', async () => {
    const store = await checked(['api', 'web'])
    await store.downloadUpdate()
    expect(store.services.map(service => service.id)).toEqual(['api', 'web'])
    await Promise.all([store.installUpdate(true), store.installUpdate(true)])
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === 'install_project_update')).toEqual([
      ['install_project_update', { rid: 21, confirmed: ['api', 'web'], saved: true }],
    ])
    expect(store.isReadyToRelaunch).toBe(true)
    updater.relaunch.mockRejectedValueOnce(Error('restart failed')).mockResolvedValueOnce(undefined)
    await expect(store.relaunchApplication()).rejects.toThrow('restart failed')
    expect(store.isReadyToRelaunch).toBe(true)
    await store.relaunchApplication()
    expect(updater.relaunch).toHaveBeenCalledTimes(2)
  })

  it.each(['signature', 'UPDATE_CHANGED', 'STOP_FAILED', 'UPDATE_TIMEOUT', 'install failed'])(
    'never announces success or restarts after %s', async fail => {
      const store = await checked(['worker'], fail)
      if (fail === 'signature') await expect(store.downloadUpdate()).rejects.toThrow(fail)
      else {
        await store.downloadUpdate()
        await expect(store.installUpdate(true)).rejects.toThrow(fail)
      }
      expect(store.errorMessage).toContain(fail)
      expect(store.isReadyToRelaunch || store.awaitingConfirmation || store.isBusy).toBe(false)
      await store.relaunchApplication()
      expect(updater.relaunch).not.toHaveBeenCalled()
    },
  )
})

it('does not remove stored credentials by deleting a model until the user confirms', async () => {
  const pinia = createPinia()
  const store = useAiSettingsStore(pinia)
  store.ready = true
  store.models = [{
    id: 'sample', name: 'Sample model', model: 'local', enabled: true,
    provider: 'openai-compatible', baseUrl: 'https://example.invalid', hasApiKey: true,
  }]
  confirmPort.mockClear()
  setTauriInvokeHandler(() => null)
  const wrapper = shallowMount(ModelSettingsPanel, {
    global: { plugins: [pinia, i18n], stubs: { Icon: true } },
  })
  try {
    await wrapper.get('.model-summary').trigger('click')
    const remove = wrapper.get('.model-item__footer .danger')
    await remove.trigger('click')
    expect(confirmPort).toHaveBeenCalledOnce()
    expect(confirmPort.mock.calls[0]?.[0].content).toContain('Sample model')
    expect(store.models).toHaveLength(1)
    expect(invokeMock).not.toHaveBeenCalled()
    confirmPort.mock.calls[0]?.[0].onPositiveClick()
    await flushPromises()
    expect(store.models).toHaveLength(0)
    expect(invokeMock).toHaveBeenCalledWith('save_ai_settings', expect.anything())
  } finally { wrapper.unmount() }
})

describe('diagnostic redaction', () => {
  it('keeps cmd switches and public options before a protected argument', () => {
    const command = 'cmd.exe /D /S /C npm run dev --port 5173'
    expect(errorMessage(command)).toBe(command)
    expect(errorMessage(command + ' --secret PRIVATE_TEST')).toBe(command + ' [redacted]')
  })

  it('reports error codes and stages without logging the original exception', () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    try {
      const error = Error('E401 Authorization: Bearer PRIVATE_TEST\nC:\\Users\\PRIVATE_TEST\\demo')
      const shown = reportError('devdock.start', error)
      expect(shown).toContain('E401')
      expect(invokeMock).toHaveBeenCalledWith('log_frontend_error', { context: 'devdock.start', message: shown })
      expect(log.mock.calls.flat().some(x => x === error)).toBe(false)
      expect([shown, ...log.mock.calls.flat()].join(' ')).not.toContain('PRIVATE_TEST')
    } finally { log.mockRestore() }
  })

  it.each([
    'HTTP 403 api_key=PRIVATE_TEST', 'HTTP 403 --password "PRIVATE_TEST value"',
    'HTTP 403 https://demo:PRIVATE_TEST@demo.invalid/p', 'HTTP 403 /home/PRIVATE_TEST/tmp',
    'HTTP 403 {"token":"PRIVATE_TEST"}', 'HTTP 403 cookie: session=PRIVATE_TEST',
    'HTTP 403 X-Api-Key: PRIVATE_TEST', 'HTTP 403 \u001b[32mBearer\u001b[0m PRIVATE_TEST',
  ])('limits and protects support output for %s', value => {
    const text = errorMessage(value + '界'.repeat(5000))
    expect(text).not.toContain('PRIVATE_TEST')
    expect(text).toContain('HTTP 403')
    expect(text.length).toBeLessThanOrEqual(2048)
  })

  it('rechecks copied diagnostics even for old log lines and limits the total size', () => {
    const lines = Array.from({ length: 2000 }, () => ({
      stream: 'stderr', level: 'error', text: 'E403 --token PRIVATE_TEST\n/home/PRIVATE_TEST/file',
    }))
    const text = diagnostics.copyableDiagnostics(lines)
    expect(text).not.toContain('PRIVATE_TEST')
    expect(text).toContain('[ERROR] [stderr] E403')
    expect(text.length).toBeLessThanOrEqual(65536)
  })
})
