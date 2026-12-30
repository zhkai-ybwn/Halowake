import { defineStore } from 'pinia'
import { loadAiSettingsFile, saveAiSettingsFile, verifyLegacyAiSettings } from '@/services/ai-settings-service'
import type { AiModelConfig, AiSettings, AiTaskType } from '@/types/ai-settings'

const STORAGE_KEY = 'lumina.ai.settings.v1'

const DEFAULT_SETTINGS: AiSettings = {
  defaultModelId: '',
  models: [],
  taskModelMap: {
    'commit-message': '',
    'change-summary': '',
  },
}

function cloneSettings(settings: AiSettings): AiSettings {
  return {
    defaultModelId: settings.defaultModelId,
    models: settings.models.map(model => ({ ...model })),
    taskModelMap: { ...settings.taskModelMap },
  }
}

function normalizeSettings(settings: Partial<AiSettings>): AiSettings {
  const models = Array.isArray(settings.models) ? settings.models.filter(isValidModelConfig) : []
  const validModelIds = new Set(models.map(model => model.id))
  const defaultModelId = settings.defaultModelId && validModelIds.has(settings.defaultModelId)
    ? settings.defaultModelId
    : models[0]?.id ?? ''

  return {
    defaultModelId,
    models,
    taskModelMap: {
      'commit-message': resolveTaskModel(settings.taskModelMap?.['commit-message'], validModelIds, defaultModelId),
      'change-summary': resolveTaskModel(settings.taskModelMap?.['change-summary'], validModelIds, defaultModelId),
    },
  }
}

function checkedSettings(data: Partial<AiSettings>, legacy = false): AiSettings {
  const knownKeys = ['models', 'defaultModelId', 'taskModelMap']
  const modelKeys = ['id', 'name', 'provider', 'model', 'baseUrl', legacy ? 'apiKey' : 'hasApiKey', 'enabled']
  if (!Array.isArray(data?.models) || Object.keys(data).some(key => !knownKeys.includes(key))
    || !data.models.every(model => isValidModelConfig(model) && Object.keys(model).every(k => modelKeys.includes(k)))) {
    throw new Error('Invalid model configuration')
  }
  const ids = new Set(data.models.map(model => model.id))
  const routing = data.taskModelMap
  if (ids.size !== data.models.length
    || (data.defaultModelId !== undefined && typeof data.defaultModelId !== 'string')
    || (routing !== undefined && (!routing || typeof routing !== 'object' || Array.isArray(routing)
      || Object.entries(routing).some(([key, id]) => !['commit-message', 'change-summary'].includes(key) || typeof id !== 'string')))) {
    throw new Error('Invalid model routing')
  }
  return normalizeSettings(data)
}

function hasLegacyKey(model: AiModelConfig) {
  return 'apiKey' in model && typeof model.apiKey === 'string' && !!model.apiKey
}

async function sameSettings(left: AiSettings, right: AiSettings) {
  const comparable = (settings: AiSettings) => [
    settings.defaultModelId, settings.taskModelMap['commit-message'], settings.taskModelMap['change-summary'],
    settings.models.map(m => [m.id, m.name, m.provider, m.baseUrl, m.model, m.enabled, !!m.hasApiKey || hasLegacyKey(m)]),
  ]
  return JSON.stringify(comparable(left)) === JSON.stringify(comparable(right))
    && (!right.models.some(hasLegacyKey) || await verifyLegacyAiSettings(right))
}

// Keep in-flight promises out of persisted or inspected Pinia state.
const saves = new WeakMap<object, Promise<void>>()

function isValidModelConfig(model: unknown): model is AiModelConfig {
  if (!model || typeof model !== 'object') return false
  const value = model as Partial<AiModelConfig>
  return Boolean(
    typeof value.id === 'string' && value.id &&
      typeof value.name === 'string' && typeof value.model === 'string' &&
      typeof value.baseUrl === 'string' && typeof value.enabled === 'boolean' &&
      (!('apiKey' in value) || value.apiKey == null || typeof value.apiKey === 'string') &&
      (value.hasApiKey === undefined || typeof value.hasApiKey === 'boolean') &&
      (value.provider === 'openai-compatible' || value.provider === 'ollama'),
  )
}

function resolveTaskModel(modelId: string | undefined, validModelIds: Set<string>, defaultModelId: string) {
  return modelId && validModelIds.has(modelId) ? modelId : defaultModelId
}

function createModelId() {
  return `model-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`
}

export const AI_TASKS: Array<{ key: AiTaskType; i18nKey: string }> = [
  { key: 'commit-message', i18nKey: 'settings.aiRouting.tasks.commitMessage' },
  { key: 'change-summary', i18nKey: 'settings.aiRouting.tasks.changeSummary' },
]

export const useAiSettingsStore = defineStore('ai-settings', {
  state: () => ({
    ...cloneSettings(DEFAULT_SETTINGS),
    ready: false,
    loading: false,
    loadError: '',
    saveError: '',
    legacyWarning: false,
  }),

  getters: {
    enabledModels: state => state.models.filter(model => model.enabled),
    defaultModel: state => state.models.find(model => model.id === state.defaultModelId && model.enabled) ?? null,
  },

  actions: {
    async initSettings() {
      if (this.loading) return
      this.loading = true
      this.ready = false
      this.loadError = ''
      this.legacyWarning = false
      try {
        await saves.get(this)
        const warn = () => { this.legacyWarning = true }
        let current = await loadAiSettingsFile(warn)
        if (current !== null) checkedSettings(current)
        let raw: string | null = null
        let legacy: AiSettings | undefined
        try {
          raw = localStorage.getItem(STORAGE_KEY)
          if (raw !== null) legacy = checkedSettings(JSON.parse(raw), true)
        } catch (error) {
          if (!current) throw error
          warn()
        }
        const importing = !current && !!legacy
        if (!current && legacy) {
          await saveAiSettingsFile(legacy, true)
          current = await loadAiSettingsFile(warn)
          if (current !== null) checkedSettings(current)
          if (!current) throw new Error('Migration verification failed')
        }
        if (legacy && current) {
          const matches = await sameSettings(current, legacy)
          if (importing && !matches) throw new Error('Migration verification failed')
          try {
            if (matches && localStorage.getItem(STORAGE_KEY) === raw) {
              localStorage.removeItem(STORAGE_KEY)
            } else warn()
          } catch { warn() }
        }
        Object.assign(this, current ? normalizeSettings(current) : cloneSettings(DEFAULT_SETTINGS))
        this.ready = true
        this.saveError = ''
      } catch (e) {
        this.loadError = String(e).includes('CREDENTIAL_UNAVAILABLE') ? 'settings.aiModels.vaultError' : 'settings.aiModels.loadError'
      } finally {
        this.loading = false
      }
    },

    async persist() {
      if (!this.ready) return
      const snapshot = cloneSettings(this)
      const previous = saves.get(this) ?? Promise.resolve()
      const next = previous.then(async () => {
        try {
          await saveAiSettingsFile(snapshot)
          this.saveError = ''
        } catch (e) {
          this.saveError = String(e).includes('CREDENTIAL_UNAVAILABLE') ? 'settings.aiModels.vaultError' : 'settings.aiModels.saveError'
        }
      })
      saves.set(this, next)
      await next
      if (saves.get(this) === next) saves.delete(this)
    },

    async waitForSaves() {
      await saves.get(this)
      if (!this.ready || this.saveError) throw new Error('Settings not saved')
    },

    createModel() {
      if (!this.ready) return ''
      const model: AiModelConfig = {
        id: createModelId(),
        name: 'OpenAI Compatible',
        provider: 'openai-compatible',
        baseUrl: 'https://api.example.com/v1',
        hasApiKey: false,
        model: '',
        enabled: true,
      }

      this.models = [...this.models, model]
      if (!this.defaultModelId) {
        this.defaultModelId = model.id
        for (const task of AI_TASKS) {
          this.taskModelMap[task.key] = model.id
        }
      }
      void this.persist()
      return model.id
    },

    updateModel(modelId: string, patch: Partial<AiModelConfig>) {
      if (!this.ready) return
      this.models = this.models.map(model => (model.id === modelId ? { ...model, ...patch } : model))
      void this.persist()
    },

    deleteModel(modelId: string) {
      if (!this.ready) return
      this.models = this.models.filter(model => model.id !== modelId)
      const fallbackId = this.models.find(model => model.enabled)?.id ?? this.models[0]?.id ?? ''

      if (this.defaultModelId === modelId) {
        this.defaultModelId = fallbackId
      }

      for (const task of AI_TASKS) {
        if (this.taskModelMap[task.key] === modelId) {
          this.taskModelMap[task.key] = this.defaultModelId || fallbackId
        }
      }

      void this.persist()
    },

    setDefaultModel(modelId: string) {
      if (!this.ready) return
      if (modelId && !this.models.some(model => model.id === modelId)) return
      this.defaultModelId = modelId
      void this.persist()
    },

    setTaskModel(task: AiTaskType, modelId: string) {
      if (!this.ready) return
      if (modelId && !this.models.some(model => model.id === modelId)) return
      this.taskModelMap = {
        ...this.taskModelMap,
        [task]: modelId,
      }
      void this.persist()
    },

    getModelForTask(task: AiTaskType) {
      const modelId = this.taskModelMap[task] || this.defaultModelId
      return this.models.find(model => model.id === modelId && model.enabled) ?? this.defaultModel
    },
  },
})
