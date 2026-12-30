<template>
  <section class="panel-section network-settings">
    <h2>{{ t('settings.network.title') }}</h2>
    <p>{{ t('settings.network.intro') }}</p>
    <label v-for="task in tasks" :key="task" class="option">
      <input type="checkbox" :checked="enabled[task]" @change="change(task, $event)" />
      <span>
        <strong>{{ t('settings.network.' + task) }}</strong>
        <span>{{ t('settings.network.' + task + 'Hint', { hosts: backgroundHosts(task) }) }}</span>
      </span>
    </label>
    <p v-if="failed" role="alert">{{ t('settings.network.failed') }}</p>
    <h3>{{ t('settings.network.manual') }}</h3>
    <p>{{ t('settings.network.manualHint') }}</p>
    <p>{{ t('settings.network.external') }}</p>
  </section>
</template>

<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { backgroundHosts, hasConsent, setConsent, type BackgroundTask } from '@/services/background-network'

const { t } = useI18n()
const tasks = ['updates', 'registry'] as const
const enabled = reactive({ updates: hasConsent('updates'), registry: hasConsent('registry') })
const failed = ref(false)

function change(task: BackgroundTask, event: Event) {
  const input = event.target as HTMLInputElement
  try {
    setConsent(task, input.checked)
    failed.value = false
  } catch {
    failed.value = true
  }
  enabled[task] = hasConsent(task)
  input.checked = enabled[task]
}
</script>

<style scoped lang="scss">
.network-settings {
  display: grid;
  gap: 12px;
  padding: 20px;
}

h2, h3, p {
  margin: 0;
}

h2 { font-size: 17px; }
h3 { font-size: 14px; }

p, .option span span {
  color: var(--lumina-text-secondary);
  font-size: 13px;
  line-height: 1.6;
  overflow-wrap: anywhere;
}

.option {
  align-items: start;
  border-top: 1px solid var(--lumina-separator);
  cursor: pointer;
  display: flex;
  gap: 10px;
  padding: 14px 0;
}

.option > span {
  display: grid;
  gap: 4px;
}

input { accent-color: var(--lumina-primary); }
[role='alert'] { color: var(--lumina-danger); }
</style>
