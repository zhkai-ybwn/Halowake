<template>
  <section class="editor-detail-panel">
    <header class="panel-header">
      <div class="panel-title-group">
        <span class="panel-eyebrow">{{ t('codexReport.editable') }}</span>
        <h3>{{ t('codexReport.workRecord') }}</h3>
      </div>

      <!-- macOS Center Segmented Switcher -->
      <div class="segmented-control" role="tablist">
        <button
          type="button"
          role="tab"
          :class="{ active: editorMode === 'markdown' }"
          @click="emit('update:editorMode', 'markdown')"
        >
          Markdown
        </button>
        <button
          type="button"
          role="tab"
          :class="{ active: editorMode === 'preview' }"
          @click="emit('update:editorMode', 'preview')"
        >
          {{ t('codexReport.preview') }}
        </button>
      </div>

      <!-- Header Action Buttons -->
      <div class="editor-actions">
        <WorkbenchButton
          :disabled="busy || !workRecord"
          @click="copyText(workRecord, t('codexReport.workRecordCopied'))"
        >
          <Icon icon="solar:copy-linear" />
          {{ t('codexReport.copyWorkRecord') }}
        </WorkbenchButton>
        <WorkbenchButton
          variant="primary"
          :disabled="busy || !workRecord"
          @click="copyForAi"
        >
          <Icon icon="solar:copy-linear" />
          {{ t('codexReport.copyForAi') }}
        </WorkbenchButton>
      </div>
    </header>
    <div class="record-scope">
      <label>
        {{ t('codexReport.outputLanguage') }}
        <select
          :value="outputLanguage"
          :disabled="busy || copyingFullReport"
          @change="emit('update:outputLanguage', ($event.target as HTMLSelectElement).value === 'en-US' ? 'en-US' : 'zh-CN')"
        >
          <option value="zh-CN">中文</option>
          <option value="en-US">English</option>
        </select>
      </label>
      <span role="status">
        {{ scopeLabel }}<span v-if="months.length"> · {{ t('codexReport.monthRule') }}</span>
      </span>
    </div>

    <div v-if="months.length" class="month-toolbar">
      <nav class="report-months" :aria-label="t('codexReport.monthDirectory')">
        <button
          v-for="month in months"
          :key="month.key"
          type="button"
          class="report-month"
          :class="{ active: month.key === activeMonth }"
          :aria-current="month.key === activeMonth ? 'true' : undefined"
          :aria-label="t('codexReport.monthSessionCount', { month: month.label, count: month.count })"
          @click="emit('select-month', month.key)"
        >
          {{ month.label }}
          <span>{{ month.count }}</span>
        </button>
      </nav>
      <WorkbenchButton
        :disabled="!canCopyFullReport || copyingFullReport"
        :aria-busy="copyingFullReport"
        @click="emit('copy-full-report')"
      >
        <Icon icon="solar:copy-linear" />
        {{ t(copyingFullReport ? 'codexReport.copyingFullReport' : 'codexReport.copyFullReportForAi') }}
      </WorkbenchButton>
    </div>

    <!-- Editor & Preview Body -->
    <div :key="activeMonth" class="editor-body">
      <WorkbenchEmptyState
        v-if="!workRecord"
        icon="solar:document-linear"
        :title="t('codexReport.noWorkRecord')"
        :description="t('codexReport.editorPlaceholder')"
      />
      <template v-else>
        <NInput
          v-if="editorMode === 'markdown'"
          :disabled="busy"
          :value="workRecord"
          type="textarea"
          :autosize="false"
          class="macos-report-editor"
          :placeholder="t('codexReport.editorPlaceholder')"
          @update:value="emit('update:workRecord', $event)"
        />
        <article v-else class="macos-markdown-preview" v-html="markdownPreview"></article>
      </template>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { marked } from 'marked'
import { NInput, useMessage } from 'naive-ui'
import WorkbenchButton from '@/components/workbench/WorkbenchButton.vue'
import WorkbenchEmptyState from '@/components/workbench/WorkbenchEmptyState.vue'
import { useLocale } from '@/composables/useLocale'

const props = defineProps<{
  workRecord: string
  busy: boolean
  scopeLabel: string
  outputLanguage: 'zh-CN' | 'en-US'
  webAiPrompt: string
  editorMode: 'markdown' | 'preview'
  months: { key: number; label: string; count: number }[]
  activeMonth?: number
  canCopyFullReport: boolean
  copyingFullReport: boolean
}>()

const emit = defineEmits<{
  (e: 'update:outputLanguage', value: 'zh-CN' | 'en-US'): void
  (e: 'update:workRecord', value: string): void
  (e: 'update:editorMode', value: 'markdown' | 'preview'): void
  (e: 'select-month', value: number): void
  (e: 'copy-full-report'): void
}>()

const { t } = useLocale()
const message = useMessage()

const markdownPreview = computed(() => {
  if (props.editorMode !== 'preview') return ''
  return marked.parse(escapeHtml(props.workRecord || t('codexReport.noWorkRecord')), { async: false })
})

function escapeHtml(value: string) {
  return value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
}

function copyForAi() {
  const combined = `${props.webAiPrompt.trim()}\n\n---\n\n${props.workRecord.trim()}`
  return copyText(combined, t('codexReport.combinedCopied'))
}

async function copyText(text: string, successMessage: string) {
  try {
    await navigator.clipboard.writeText(text)
    message.success(successMessage)
  } catch {
    message.error(t('codexReport.copyRetry'))
  }
}
</script>

<style scoped lang="scss">
.editor-detail-panel {
  background: var(--lumina-surface-2);
  border: 0.5px solid var(--lumina-separator);
  border-radius: var(--lumina-radius-md);
  box-shadow: var(--lumina-shadow-sm);
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
}

.panel-header {
  align-items: center;
  border-bottom: 0.5px solid var(--lumina-separator);
  display: flex;
  flex: 0 0 auto;
  justify-content: space-between;
  padding: 8px 12px;
}

.panel-title-group {
  display: flex;
  flex-direction: column;
  gap: 1px;

  .panel-eyebrow {
    color: var(--lumina-text-tertiary);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }

  h3 {
    color: var(--lumina-text);
    font-size: 13px;
    font-weight: 600;
    margin: 0;
  }
}

.segmented-control {
  background: var(--lumina-surface-3);
  border-radius: var(--lumina-radius-xs);
  display: flex;
  gap: 2px;
  padding: 2px;

  button {
    background: transparent;
    border: none;
    border-radius: var(--lumina-radius-xs);
    color: var(--lumina-text-secondary);
    cursor: pointer;
    font-size: 11px;
    font-weight: 500;
    padding: 3px 12px;
    text-align: center;
    transition: all var(--lumina-duration-fast) var(--lumina-ease-out);

    &:hover {
      color: var(--lumina-text);
    }

    &.active {
      background: var(--lumina-surface-elevated);
      box-shadow: var(--lumina-shadow-xs);
      color: var(--lumina-primary);
      font-weight: 600;
    }
  }
}

.editor-actions {
  display: flex;
  gap: 6px;
}

.month-toolbar {
  align-items: center;
  border-bottom: 0.5px solid var(--lumina-separator);
  display: flex;
  flex: 0 0 auto;
  gap: 8px;
  padding: 4px 12px;
}

.report-months {
  display: flex;
  flex: 1;
  flex-wrap: wrap;
  gap: 4px;
  max-height: 84px;
  min-width: 0;
  overflow-y: auto;
  padding: 3px;
}

.report-month {
  align-items: baseline;
  background: transparent;
  border: 1px solid transparent;
  border-radius: var(--lumina-radius-xs);
  color: var(--lumina-text-secondary);
  cursor: pointer;
  display: inline-flex;
  font-size: 11px;
  gap: 4px;
  padding: 3px 6px;
  white-space: nowrap;

  span {
    color: var(--lumina-text-tertiary);
    font-size: 10px;
  }

  &:hover {
    background: var(--lumina-surface-3);
    color: var(--lumina-text);
  }

  &.active {
    background: var(--lumina-primary-soft);
    border-color: var(--lumina-primary);
    color: var(--lumina-primary);
  }
}

.editor-body {
  display: flex;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  padding: 10px 12px;
}

.macos-report-editor {
  background: var(--lumina-surface-elevated);
  border-radius: var(--lumina-radius-sm);
  flex: 1;
  height: 100%;
}

.editor-detail-panel :deep(.macos-report-editor .n-input-wrapper),
.editor-detail-panel :deep(.macos-report-editor .n-input__textarea-el) {
  height: 100%;
}

.editor-detail-panel :deep(textarea) {
  font-family: var(--lumina-font-mono, ui-monospace, SFMono-Regular, Consolas, monospace);
  font-size: 12px;
  line-height: 1.7;
}

.macos-markdown-preview {
  background: var(--lumina-surface-elevated);
  border: 0.5px solid var(--lumina-separator);
  border-radius: var(--lumina-radius-sm);
  box-sizing: border-box;
  color: var(--lumina-text);
  flex: 1;
  font-size: 13px;
  line-height: 1.7;
  min-height: 0;
  overflow-y: auto;
  padding: 16px 20px;

  :deep(h1),
  :deep(h2),
  :deep(h3) {
    border-bottom: 0.5px solid var(--lumina-separator);
    color: var(--lumina-text);
    margin-top: 1.2em;
    padding-bottom: 0.3em;
  }

  :deep(h1) {
    font-size: 17px;
  }
  :deep(h2) {
    font-size: 15px;
  }
  :deep(h3) {
    font-size: 13.5px;
  }

  :deep(p),
  :deep(ul),
  :deep(ol) {
    margin: 0.6em 0;
  }

  :deep(li) {
    margin: 0.25em 0;
  }

  :deep(code) {
    background: var(--lumina-surface-3);
    border-radius: var(--lumina-radius-xs);
    color: var(--lumina-primary);
    font-family: var(--lumina-font-mono, monospace);
    font-size: 0.9em;
    padding: 2px 5px;
  }

  :deep(pre) {
    background: var(--lumina-surface-2);
    border: 0.5px solid var(--lumina-separator);
    border-radius: var(--lumina-radius-sm);
    overflow-x: auto;
    padding: 10px 14px;

    code {
      background: transparent;
      color: inherit;
      padding: 0;
    }
  }

  :deep(blockquote) {
    border-left: 3px solid var(--lumina-primary);
    color: var(--lumina-text-secondary);
    margin: 0.8em 0;
    padding-left: 12px;
  }
}
.record-scope {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 12px;
  align-items: center;
  padding: 4px 14px;
  font-size: 12px;
  overflow-wrap: anywhere;
  color: var(--lumina-text-secondary);
}
.record-scope select {
  color: inherit;
  font: inherit;
  background: var(--lumina-bg-card);
}
</style>
