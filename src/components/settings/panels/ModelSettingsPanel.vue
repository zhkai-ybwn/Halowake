<template>
  <section class="panel-section">
    <div class="panel-header">
      <div>
        <h2>{{ t('settings.aiModels.title') }}</h2>
        <p>{{ t('settings.aiModels.description') }}</p>
      </div>
      <button class="action-button" type="button" :disabled="!aiSettings.ready" @click="createModel">
        {{ t('settings.aiModels.add') }}
      </button>
    </div>

    <div v-if="aiSettings.loadError || aiSettings.saveError" role="alert" class="empty-state">
      {{ t(aiSettings.loadError || aiSettings.saveError) }}
      <button
        class="ghost-button"
        type="button"
        :disabled="aiSettings.loading"
        @click="aiSettings.loadError ? aiSettings.initSettings() : aiSettings.persist()"
      >
        {{ t('settings.aiModels.retry') }}
      </button>
    </div>
    <p v-if="aiSettings.legacyWarning" role="status">{{ t('settings.aiModels.legacyWarning') }}</p>
    <div class="model-list">
      <div v-if="!aiSettings.models.length" class="empty-state">
        {{ t('settings.aiModels.empty') }}
      </div>

      <article v-for="model in aiSettings.models" :key="model.id" class="model-item">
        <button
          type="button"
          class="model-summary"
          :aria-expanded="expandedId === model.id"
          @click="toggleExpanded(model.id)"
        >
          <div class="model-summary__main">
            <Icon :icon="expandedId === model.id ? 'solar:alt-arrow-down-linear' : 'solar:alt-arrow-right-linear'" />
            <div class="model-summary__text">
              <strong>{{ model.name || t('settings.aiModels.untitled') }}</strong>
              <span>{{ providerLabel(model.provider) }} · {{ model.model || t('settings.aiModels.modelNameEmpty') }}</span>
            </div>
          </div>

          <span class="model-url">{{ model.baseUrl }}</span>

          <div class="model-summary__meta">
            <span v-if="model.id === aiSettings.defaultModelId" class="badge primary">{{ t('settings.aiModels.defaultBadge') }}</span>
            <span class="badge" :class="{ muted: !model.enabled }">
              {{ model.enabled ? t('settings.aiModels.enabled') : t('settings.aiModels.disabled') }}
            </span>
          </div>
        </button>

          <div v-if="expandedId === model.id" class="model-editor">
          <div class="model-editor__toolbar">
            <NCheckbox
              class="inline-toggle"
              :checked="model.enabled"
              @update:checked="checked => updateModel(model.id, { enabled: Boolean(checked) })"
            >
              {{ t('settings.aiModels.enabled') }}
            </NCheckbox>

            <button
              class="ghost-button"
              type="button"
              :disabled="model.id === aiSettings.defaultModelId"
              @click="setDefaultModel(model.id)"
            >
              {{ t('settings.aiModels.setDefault') }}
            </button>
          </div>

          <div class="form-grid">
            <label class="field">
              <span>{{ t('settings.aiModels.name') }}</span>
              <input :value="model.name" @input="updateModel(model.id, { name: ($event.target as HTMLInputElement).value })" />
            </label>

            <label class="field">
              <span>{{ t('settings.aiModels.provider') }}</span>
              <NSelect
                class="field-select"
                :value="model.provider"
                :disabled="model.hasApiKey || !!savingSecret"
                :options="providerOptions"
                size="small"
                @update:value="value => updateModel(model.id, { provider: value as AiProviderType })"
              />
            </label>

            <label class="field">
              <span>{{ t('settings.aiModels.baseUrl') }}</span>
              <input
                :value="model.baseUrl"
                :disabled="model.hasApiKey || !!savingSecret"
                placeholder="https://api.example.com/v1"
                @input="updateModel(model.id, { baseUrl: ($event.target as HTMLInputElement).value })"
              />
            </label>

            <label class="field">
              <span>{{ t('settings.aiModels.modelName') }}</span>
              <input
                :value="model.model"
                placeholder="qwen3:8b"
                @input="updateModel(model.id, { model: ($event.target as HTMLInputElement).value })"
              />
            </label>

            <form class="field field--wide" @submit.prevent="saveSecret(model, $event)">
              <label class="field">
                <span>{{ t('settings.aiModels.apiKey') }}</span>
                <input
                  name="credential"
                  type="password"
                  autocomplete="new-password"
                  :disabled="!!savingSecret"
                  :placeholder="t(model.hasApiKey ? 'settings.aiModels.keyReplace' : 'settings.aiModels.apiKeyEmpty')"
                  required
                />
              </label>
              <span>{{ t('settings.aiModels.keyHint') }}</span>
              <div class="footer-actions">
                <button class="ghost-button" type="submit" :disabled="!!savingSecret">
                  {{ t('settings.aiModels.keySave') }}
                </button>
                <button v-if="model.hasApiKey" class="ghost-button danger" type="button" :disabled="!!savingSecret" @click="removeSecret(model)">
                  {{ t('settings.aiModels.keyRemove') }}
                </button>
              </div>
            </form>
          </div>

          <div class="model-item__footer">
            <span
              class="test-result"
              :class="{ error: testErrors[model.id] }"
              role="status"
              aria-live="polite"
            >
              {{ testErrors[model.id] || testResults[model.id] || t(model.hasApiKey ? 'settings.aiModels.keyStored' : 'settings.aiModels.apiKeyEmpty') }}
            </span>
            <div class="footer-actions">
              <button class="ghost-button" type="button" :disabled="testingId === model.id || !!savingSecret" @click="testModel(model)">
                {{ testingId === model.id ? t('settings.aiModels.testing') : t('settings.aiModels.test') }}
              </button>
              <button class="ghost-button danger" type="button" :disabled="!!savingSecret" @click="deleteModel(model)">
                {{ t('settings.aiModels.delete') }}
              </button>
            </div>
          </div>
        </div>
      </article>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { NCheckbox, NSelect, useDialog } from 'naive-ui'
import { useI18n } from 'vue-i18n'
import { modelDestination, setModelSecret, testAiModelConnection } from '@/services/ai-settings-service'
import { useAiSettingsStore } from '@/stores/ai-settings'
import type { AiModelConfig, AiProviderType } from '@/types/ai-settings'

const aiSettings = useAiSettingsStore()
const dialog = useDialog()
const { t } = useI18n({ useScope: 'global' })
const testingId = ref('')
const savingSecret = ref('')
const expandedId = ref('')
const testResults = reactive<Record<string, string>>({})
const testErrors = reactive<Record<string, string>>({})
const providerOptions = computed(() => [
  { label: t('settings.aiModels.openaiCompatible'), value: 'openai-compatible' },
  { label: t('settings.aiModels.ollama'), value: 'ollama' },
])

function createModel() {
  expandedId.value = aiSettings.createModel()
}

function updateModel(modelId: string, patch: Partial<AiModelConfig>) {
  aiSettings.updateModel(modelId, patch)
  delete testResults[modelId]
  delete testErrors[modelId]
}

function deleteModel(model: AiModelConfig) {
  const remove = () => {
    aiSettings.deleteModel(model.id)
    if (expandedId.value === model.id) expandedId.value = ''
  }
  if (!model.hasApiKey) return remove()
  dialog.warning({
    title: t('settings.aiModels.delete'),
    content: t('settings.aiModels.deleteWithKey', { name: model.name || model.model }),
    positiveText: t('settings.aiModels.delete'),
    negativeText: t('common.cancel'),
    onPositiveClick: remove,
  })
}

function testModel(model: AiModelConfig) {
  const target = modelDestination(model, true)
  if (!target) {
    testErrors[model.id] = t('settings.aiModels.invalidEndpoint')
    return
  }
  const snapshot = { ...model }
  dialog.warning({
    title: t('settings.aiModels.test'),
    content: t('settings.aiModels.confirmTest', { address: target }),
    positiveText: t('settings.aiModels.test'),
    negativeText: t('common.cancel'),
    onPositiveClick: async () => {
      const current = aiSettings.models.find(item => item.id === snapshot.id)
      if (!current || current !== model || modelDestination(current, true) !== target
        || current.hasApiKey !== snapshot.hasApiKey || current.model !== snapshot.model) return
      await runConnectionTest(snapshot)
    },
  })
}

async function runConnectionTest(model: AiModelConfig) {
  testingId.value = model.id
  delete testResults[model.id]
  delete testErrors[model.id]

  try {
    testResults[model.id] = await testAiModelConnection(model)
  } catch (error) {
    testErrors[model.id] = error instanceof Error ? error.message : String(error)
  } finally {
    testingId.value = ''
  }
}

async function changeSecret(model: AiModelConfig, secret: string | null) {
  if (savingSecret.value) return
  savingSecret.value = model.id
  delete testErrors[model.id]
  delete testResults[model.id]
  try {
    await aiSettings.waitForSaves()
    if (!aiSettings.models.includes(model)) return
    await setModelSecret(model, secret)
    aiSettings.models = aiSettings.models.map(item => item.id === model.id ? { ...item, hasApiKey: secret !== null } : item)
  } catch {
    testErrors[model.id] = t('settings.aiModels.vaultError')
  } finally {
    savingSecret.value = ''
  }
}

async function saveSecret(model: AiModelConfig, event: Event) {
  const form = event.currentTarget as HTMLFormElement
  const input = form.elements.namedItem('credential') as HTMLInputElement
  const secret = input.value.trim()
  input.value = ''
  if (!secret || !modelDestination(model, true)) {
    testErrors[model.id] = t('settings.aiModels.invalidEndpoint')
    return
  }
  await changeSecret(model, secret)
}

function removeSecret(model: AiModelConfig) {
  dialog.warning({
    title: t('settings.aiModels.keyRemove'),
    content: t('settings.aiModels.keyRemoveConfirm', { name: model.name }),
    positiveText: t('settings.aiModels.keyRemove'),
    negativeText: t('common.cancel'),
    onPositiveClick: () => changeSecret(model, null),
  })
}

function toggleExpanded(modelId: string) {
  expandedId.value = expandedId.value === modelId ? '' : modelId
}

function setDefaultModel(modelId: string) {
  aiSettings.setDefaultModel(modelId)
}

function providerLabel(provider: AiProviderType) {
  return provider === 'ollama' ? t('settings.aiModels.ollama') : t('settings.aiModels.openaiCompatible')
}
</script>

<style scoped lang="scss">
.panel-section,
.model-item {
  background: var(--lumina-card-bg);
  border: 1px solid var(--lumina-card-border);
  border-radius: 8px;
}

.panel-section {
  max-width: 1040px;
  overflow: hidden;
  padding: 0;
}

.panel-header,
.model-item__footer {
  align-items: center;
  gap: var(--lumina-gap-md);
}

.panel-header {
  background: color-mix(in srgb, var(--lumina-surface-2) 70%, var(--lumina-card-bg));
  border-bottom: 1px solid var(--lumina-card-border);
  display: flex;
  justify-content: space-between;
  padding: 18px 20px;
}

h2 {
  font-size: 18px;
  line-height: 1.25;
  margin: 0 0 6px;
}

p {
  color: var(--lumina-text-secondary);
  margin: 0;
}

.model-list {
  background: var(--lumina-surface-1);
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px;
}

.model-item {
  background: var(--lumina-surface-2);
  overflow: hidden;
}

.empty-state {
  border: 1px dashed var(--lumina-card-border);
  border-radius: var(--lumina-radius-lg);
  color: var(--lumina-text-secondary);
  padding: var(--lumina-gap-lg);
  text-align: center;
}

.model-summary {
  align-items: center;
  background: transparent;
  border: 0;
  color: inherit;
  cursor: pointer;
  display: grid;
  font: inherit;
  gap: 16px;
  grid-template-columns: minmax(260px, 1.2fr) minmax(220px, 0.8fr) auto;
  min-height: 58px;
  padding: 0 14px;
  text-align: left;
  transition: background 0.18s ease;
  width: 100%;

  &:hover,
  &:focus-visible {
    background: var(--lumina-button-secondary-hover);
    outline: none;
  }
}

.model-summary__main,
.model-summary__meta,
.model-editor__toolbar {
  align-items: center;
  display: flex;
  gap: var(--lumina-gap-sm);
  min-width: 0;
}

.model-summary__main {
  flex: 1;
}

.model-summary__main > svg {
  color: var(--lumina-text-secondary);
  flex: 0 0 auto;
  height: 16px;
  width: 16px;
}

.model-summary__text {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.model-summary__text strong,
.model-summary__text span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.model-summary__text span {
  color: var(--lumina-text-secondary);
  font-size: 12px;
}

.model-url {
  color: var(--lumina-text-secondary);
  font-size: 12px;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.badge {
  align-items: center;
  background: var(--lumina-surface-1);
  border-radius: 999px;
  color: var(--lumina-text-secondary);
  display: inline-flex;
  font-size: 11px;
  height: 22px;
  padding: 0 8px;
  white-space: nowrap;
}

.badge.primary {
  background: var(--lumina-primary-soft);
  color: var(--lumina-primary);
}

.badge.muted {
  opacity: 0.65;
}

.model-editor {
  background: var(--lumina-card-bg);
  border-top: 1px solid var(--lumina-card-border);
  padding: 0 14px 14px;
}

.model-editor__toolbar {
  justify-content: space-between;
  padding-top: var(--lumina-gap-md);
}

.form-grid {
  display: grid;
  gap: 12px;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  margin: 12px 0;
}

.field {
  color: var(--lumina-text-secondary);
  display: flex;
  flex-direction: column;
  font-size: 12px;
  gap: 6px;
}

.field--wide {
  grid-column: 1 / -1;
}

input {
  background: var(--lumina-surface-2);
  border: 1px solid var(--lumina-card-border);
  border-radius: 6px;
  box-sizing: border-box;
  color: var(--lumina-text);
  height: 32px;
  padding: 0 10px;
}

.field-select {
  width: 100%;
}

:deep(.field-select .n-base-selection) {
  background: var(--lumina-surface-2);
  border-radius: 6px;
  min-height: 32px;
}

:deep(.field-select .n-base-selection-label) {
  color: var(--lumina-text);
}

.inline-toggle {
  color: var(--lumina-text-secondary);
  font-size: 12px;
}

:deep(.inline-toggle .n-checkbox__label) {
  color: var(--lumina-text-secondary);
  font-size: 12px;
}

.action-button,
.ghost-button {
  background: var(--lumina-button-secondary-bg);
  border: 1px solid var(--lumina-card-border);
  border-radius: 6px;
  color: var(--lumina-text);
  cursor: pointer;
  height: 30px;
  padding: 0 12px;
}

.action-button {
  background: var(--lumina-primary);
  border-color: var(--lumina-primary);
  color: var(--lumina-on-accent);
}

.danger {
  color: var(--lumina-danger);
}

.footer-actions {
  display: flex;
  flex: 0 0 auto;
  gap: 8px;
}

.footer-actions .ghost-button {
  white-space: nowrap;
}

.model-item__footer {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
}

.test-result {
  color: var(--lumina-text-secondary);
  font-size: 12px;
  line-height: 1.5;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.test-result.error {
  background: color-mix(in srgb, var(--lumina-danger) 8%, transparent);
  border: 1px solid color-mix(in srgb, var(--lumina-danger) 22%, transparent);
  border-radius: 6px;
  color: var(--lumina-danger);
  max-height: 64px;
  overflow: auto;
  overflow-wrap: anywhere;
  padding: 8px 10px;
  text-overflow: clip;
  white-space: normal;
}

@media (max-width: 720px) {
  .model-item__footer {
    grid-template-columns: 1fr;
  }

  .footer-actions {
    justify-content: flex-end;
  }
}
</style>
