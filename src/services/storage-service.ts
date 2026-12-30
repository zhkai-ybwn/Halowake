import { invoke } from '@tauri-apps/api/core'
import type {
  AgentStorageOverview,
  AgentCacheCleanupResult,
  CompleteStorageCleanupResult,
  CleanupPreview,
  CleanupScope,
  PreparedCleanup,
  NativeStorageOverview,
  StorageCleanupResult,
  StorageOverview,
  StorageSettings,
} from '@/types/storage'

export async function scanAgentStorage(): Promise<AgentStorageOverview> {
  return invoke<AgentStorageOverview>('scan_agent_storage')
}

export async function openAgentStorageFolder(path: string): Promise<void> {
  return invoke<void>('open_agent_storage_folder', { path })
}

export async function clearAgentCache(key: string): Promise<AgentCacheCleanupResult> {
  return invoke<AgentCacheCleanupResult>('clear_agent_cache', { key })
}

const EXPIRABLE_STORAGE_ENTRIES = [
  { key: 'lumina.git.commitMessageHistory', timestampKey: 'createdAt' },
  { key: 'lumina.devdock.recentCommands.v1', timestampKey: 'usedAt' },
] as const

export async function loadStorageSettings(): Promise<StorageSettings> {
  return invoke<StorageSettings>('load_storage_settings')
}

export async function saveStorageSettings(settings: StorageSettings): Promise<StorageSettings> {
  return invoke<StorageSettings>('save_storage_settings', { settings })
}

export async function getStorageOverview(): Promise<StorageOverview> {
  const native = await invoke<NativeStorageOverview>('get_storage_overview')
  const localStorageBytes = measureLocalStorage()
  return {
    ...native,
    localStorageBytes,
    totalBytes: native.totalBytes + localStorageBytes,
  }
}

const legacyModelsKey = 'lumina.ai.settings.v1'

function prepareLocal(scope: CleanupScope, cutoff: number) {
  const changes = new Map<string, { before: string; after: string | null }>()
  let count = 0
  if (scope === 'legacyModels') {
    const raw = localStorage.getItem(legacyModelsKey)
    if (raw !== null) {
      count++
      changes.set(legacyModelsKey, { before: raw, after: null })
    }
  }
  const failures: string[] = []
  if (scope === 'expired') {
    for (const { key, timestampKey } of EXPIRABLE_STORAGE_ENTRIES) {
      const raw = localStorage.getItem(key)
      if (raw === null) continue
      try {
        const records: unknown = JSON.parse(raw)
        if (!Array.isArray(records)) throw new Error()
        const retained = records.filter(record => {
          const timestamp = record?.[timestampKey]
          return typeof timestamp !== 'number' || !Number.isFinite(timestamp) || timestamp >= cutoff
        })
        if (retained.length === records.length) continue
        count += records.length - retained.length
        changes.set(key, { before: raw, after: JSON.stringify(retained) })
      } catch {
        failures.push('webview')
      }
    }
  }
  return {
    count,
    assertUnchanged() {
      for (const [key, entry] of changes) {
        if (localStorage.getItem(key) !== entry.before) throw new Error('CLEANUP_CHANGED')
      }
    },
    applyLocal(errors: string[]) {
      errors.push(...failures)
      let reclaimed = 0
      const size = (value: string) => new TextEncoder().encode(value).byteLength
      for (const [key, entry] of changes) {
        try {
          if (localStorage.getItem(key) !== entry.before) throw new Error()
          if (entry.after === null) localStorage.removeItem(key)
          else localStorage.setItem(key, entry.after)
          if (localStorage.getItem(key) !== entry.after) throw new Error()
          reclaimed += Math.max(0, size(entry.before) - size(entry.after ?? ''))
        } catch { errors.push('webview') }
      }
      return reclaimed
    },
  }
}

export async function previewStorageCleanup(scope: CleanupScope): Promise<PreparedCleanup> {
  const plan = await invoke<CleanupPreview>('preview_storage_cleanup', { scope })
  if (plan.scope !== scope || !plan.token || !Number.isSafeInteger(plan.cutoff)) throw new Error('CLEANUP_CHANGED')
  const { count, ...local } = prepareLocal(scope, plan.cutoff)
  return { ...plan, counts: { ...plan.counts, webview: count }, ...local }
}

export async function runStorageCleanup(
  force: boolean,
  preview?: PreparedCleanup,
): Promise<CompleteStorageCleanupResult> {
  if (force !== !!preview) throw new Error('CLEANUP_CHANGED')
  preview?.assertUnchanged()
  const native = await invoke<StorageCleanupResult>('run_storage_cleanup', { force, token: preview?.token })
  const failures = [...native.failures]
  let localStorageReclaimedBytes = 0
  if (native.performed) {
    try {
      const cutoff = preview?.cutoff ?? native.cutoff
      if (cutoff === null || !Number.isSafeInteger(cutoff) || cutoff < 0) throw new Error('CLEANUP_CHANGED')
      const local = preview ?? prepareLocal('expired', cutoff)
      localStorageReclaimedBytes = local.applyLocal(failures)
    } catch { failures.push('webview') }
  }
  return {
    ...native,
    failures: [...new Set(failures)],
    localStorageReclaimedBytes,
    totalReclaimedBytes: native.reclaimedBytes + localStorageReclaimedBytes,
  }
}

function measureLocalStorage() {
  const encoder = new TextEncoder()
  let bytes = 0
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index)
    if (!key) continue
    bytes += encoder.encode(key).byteLength
    bytes += encoder.encode(localStorage.getItem(key) ?? '').byteLength
  }
  return bytes
}
