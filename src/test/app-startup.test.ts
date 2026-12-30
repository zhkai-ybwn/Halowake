import { flushPromises, shallowMount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { expect, it, vi } from 'vitest'
import App from '@/App.vue'
import config from '../../src-tauri/tauri.conf.json'
import { useAiSettingsStore } from '@/stores/ai-settings'
import type { AiSettings } from '@/types/ai-settings'
import naive from '@/plugins/naive'
import { invokeMock, setTauriInvokeHandler } from '@/test/setup'

const { checkForUpdates } = vi.hoisted(() => ({ checkForUpdates: vi.fn() }))
vi.mock('@/stores/updater', () => ({ useUpdaterStore: () => ({ checkForUpdates }) }))

it.each([
  { mainWindow: true, consent: 'absent', calls: 0 },
  { mainWindow: true, consent: 'old-endpoint', calls: 0 },
  { mainWindow: true, consent: 'current', calls: 1 },
  { mainWindow: true, consent: 'revoked', calls: 0 },
  { mainWindow: true, consent: 'offline', calls: 0 },
  { mainWindow: false, consent: 'current', calls: 0 },
])('checks for updates only with current main-window consent ($mainWindow, $consent)', async ({ mainWindow, consent, calls }) => {
  const key = 'lumina.network.v1.updates'
  if (consent !== 'absent') {
    localStorage.setItem(key, JSON.stringify(consent === 'old-endpoint' ? ['https://old.invalid'] : config.plugins.updater.endpoints))
  }
  if (consent === 'offline') vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false)
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/', component: { template: '<div />' } }],
  })
  await router.push('/')
  setTauriInvokeHandler(() => null)
  checkForUpdates.mockClear()
  vi.useFakeTimers()
  const wrapper = shallowMount(App, {
    props: { mainWindow },
    global: { plugins: [createPinia(), router, naive] },
  })
  try {
    if (consent === 'revoked') localStorage.removeItem(key)
    await vi.advanceTimersByTimeAsync(3000)
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === 'get_initial_markdown_file'))
      .toHaveLength(mainWindow ? 1 : 0)
    expect(checkForUpdates).toHaveBeenCalledTimes(calls)
  } finally {
    wrapper.unmount()
    vi.useRealTimers()
    vi.restoreAllMocks()
  }
})

const legacyKey = 'lumina.ai.settings.v1'
const fixture: AiSettings = {
  defaultModelId: 'local',
  models: [{ id: 'local', name: 'local', provider: 'ollama', model: 'model', baseUrl: 'http://localhost', enabled: true }],
  taskModelMap: { 'commit-message': 'local', 'change-summary': 'local' },
}

it('never writes AI settings on read failure, then retries loading the actual record', async () => {
  const ai = useAiSettingsStore(createPinia())
  localStorage.setItem(legacyKey, JSON.stringify(fixture))
  setTauriInvokeHandler(command => {
    if (command === 'load_ai_settings') throw new Error('read failed')
    return null
  })
  await ai.initSettings()
  ai.createModel()
  await flushPromises()
  expect(invokeMock.mock.calls.map(([command]) => command)).toEqual(['load_ai_settings'])
  expect(ai.models).toHaveLength(0)
  expect(ai.loadError).toBeTruthy()
  expect(localStorage.getItem(legacyKey)).toBeTruthy()
  setTauriInvokeHandler(() => fixture)
  await ai.initSettings()
  expect(ai.loadError).toBe('')
  expect(ai.models).toHaveLength(1)
  expect(localStorage.getItem(legacyKey)).toBeNull()
})

it.each(['valid', 'changed', 'damaged', 'failed save'])('verifies legacy AI migration before cleanup (%s)', async outcome => {
  const ai = useAiSettingsStore(createPinia())
  localStorage.setItem(legacyKey, outcome === 'damaged' ? '{' : JSON.stringify(fixture))
  let stored: AiSettings | null = null
  setTauriInvokeHandler((command, args) => {
    if (command === 'load_ai_settings') return stored
    if (command === 'save_ai_settings') {
      if (outcome === 'failed save') throw new Error('read only')
      stored = outcome === 'changed' ? { ...fixture, models: [] } : args?.settings as AiSettings
    }
    return null
  })
  await ai.initSettings()
  expect(localStorage.getItem(legacyKey) === null).toBe(outcome === 'valid')
  expect(Boolean(ai.loadError)).toBe(outcome !== 'valid')
  if (outcome === 'damaged') expect(invokeMock).toHaveBeenCalledTimes(1)
  if (outcome === 'valid') {
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).toEqual(['load_ai_settings', 'save_ai_settings', 'load_ai_settings'])
    expect(invokeMock.mock.calls[1]?.[1]?.onlyIfEmpty).toBe(true)
  }
})

it('orders rapid model saves and retries the latest failed snapshot', async () => {
  const ai = useAiSettingsStore(createPinia())
  const names: string[] = []
  let complete!: () => void
  setTauriInvokeHandler((command, args) => {
    if (command === 'load_ai_settings') return fixture
    const settings = args?.settings as AiSettings
    names.push(settings.models[0]!.name)
    if (names.length === 1) return new Promise<void>(resolve => { complete = resolve })
    if (names.length === 2) throw new Error('read only')
  })
  await ai.initSettings()
  ai.updateModel('local', { name: 'first' })
  await flushPromises()
  ai.updateModel('local', { name: 'last' })
  await flushPromises()
  expect(names).toEqual(['first'])
  complete()
  await flushPromises()
  expect(names).toEqual(['first', 'last'])
  expect(ai.saveError).toBeTruthy()
  await ai.persist()
  expect(names).toEqual(['first', 'last', 'last'])
  expect(ai.saveError).toBe('')
})

it.each([
  { ...fixture, taskModelMap: 'malformed' },
  { ...fixture, models: [fixture.models[0], fixture.models[0]] },
  { ...fixture, futureOption: true },
  { ...fixture, models: [{ ...fixture.models[0], futureOption: true }] },
])('preserves malformed or unsupported legacy configuration without normalization writes', async raw => {
  const store = useAiSettingsStore(createPinia())
  localStorage.setItem(legacyKey, JSON.stringify(raw))
  setTauriInvokeHandler(() => null)
  await store.initSettings()
  expect(store.ready).toBe(false)
  expect(invokeMock.mock.calls.map(([command]) => command)).toEqual(['load_ai_settings'])
  expect(localStorage.getItem(legacyKey)).toBe(JSON.stringify(raw))
})

it('stores only the credential status in Pinia, never a key or vault reference', async () => {
  const settings = useAiSettingsStore(createPinia())
  const model = { ...fixture.models[0]!, hasApiKey: true }
  setTauriInvokeHandler(command => {
    if (command === 'load_ai_settings') return { settings: { ...fixture, models: [model] } }
    return undefined
  })
  await settings.initSettings()
  expect(settings.ready).toBe(true)
  expect(settings.models[0]?.hasApiKey).toBe(true)
  await settings.persist()
  expect(invokeMock.mock.calls[1]?.[1]).toEqual({
    settings: { ...fixture, models: [fixture.models[0]] }, onlyIfEmpty: false,
  })
  setTauriInvokeHandler(() => ({ ...fixture, models: [{ ...model, apiKey: 'private-fixture' }] }))
  await settings.initSettings()
  expect(settings.ready).toBe(false)
  expect(JSON.stringify(settings.$state)).not.toContain('private-fixture')
})

it.each([true, false])('requires backend equality before removing a legacy browser credential (%s)', async matches => {
  const ai = useAiSettingsStore(createPinia())
  const old = { ...fixture, models: [{ ...fixture.models[0]!, apiKey: 'sensitive-fixture' }] }
  const current = { ...fixture, models: [{ ...fixture.models[0]!, hasApiKey: true }] }
  localStorage.setItem(legacyKey, JSON.stringify(old))
  let stored = false
  setTauriInvokeHandler((command, args) => {
    if (command === 'load_ai_settings') return stored ? { settings: current } : null
    if (command === 'save_ai_settings') {
      expect(args?.onlyIfEmpty).toBe(true)
      stored = true
      return
    }
    if (command === 'verify_legacy_ai_settings') return matches
    throw new Error('unexpected IPC')
  })
  await ai.initSettings()
  expect(localStorage.getItem(legacyKey) === null).toBe(matches)
  expect(ai.ready).toBe(matches)
  expect(JSON.stringify(ai.$state)).not.toContain('sensitive-fixture')
})
