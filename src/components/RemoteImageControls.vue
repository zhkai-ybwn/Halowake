<template>
  <div v-if="origins.length" class="image-access">
    <button v-for="origin in origins" :key="origin" type="button" :aria-pressed="grants.has(origin)" @click="toggle(origin)">
      {{ t(grants.has(origin) ? 'markdownPreview.revokeImages' : 'markdownPreview.loadImages', { origin }) }}
    </button>
    <span v-if="failures.size" role="status">{{ t('markdownPreview.imageFailed') }}</span>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, shallowReactive, watch } from 'vue'
import { useI18n } from 'vue-i18n'

const props = defineProps<{ images: string[]; target: HTMLElement | null }>()
const { t } = useI18n({ useScope: 'global' })
const origins = computed(() => [...new Set(props.images.map(src => new URL(src).origin))])
const failures = shallowReactive(new Set<string>())
const grants = shallowReactive(new Map<string, {
  controller: AbortController
  blobs: Map<HTMLImageElement, string>
}>())

function revoke(origin: string) {
  const grant = grants.get(origin)
  if (!grant) return
  grants.delete(origin)
  failures.delete(origin)
  grant.controller.abort()
  for (const [image, url] of grant.blobs) {
    image.removeAttribute('src')
    URL.revokeObjectURL(url)
  }
}

function revokeAll() {
  for (const origin of grants.keys()) revoke(origin)
}

function toggle(origin: string) {
  if (grants.has(origin)) return revoke(origin)
  const target = props.target
  if (!target) return
  const controller = new AbortController()
  const blobs = new Map<HTMLImageElement, string>()
  grants.set(origin, { controller, blobs })
  const { signal } = controller
  for (const image of target.querySelectorAll<HTMLImageElement>('img[data-external-image]')) {
    const src = props.images[Number(image.dataset.externalImage)]
    if (!src || new URL(src).origin !== origin) continue
    void fetch(src, { signal, credentials: 'omit', referrerPolicy: 'no-referrer', redirect: 'error' })
      .then(async response => {
        if (!response.ok || !/^image\/(png|gif|jpeg|webp|avif)(;|$)/i.test(response.headers.get('content-type') ?? '')) {
          throw new Error('Image unavailable')
        }
        const blob = await response.blob()
        if (signal.aborted || !target.contains(image)) return
        const url = URL.createObjectURL(blob)
        blobs.set(image, url)
        image.src = url
      })
      .catch(() => { if (!signal.aborted) failures.add(origin) })
  }
}

watch([() => props.images, () => props.target], revokeAll, { flush: 'sync' })
onDeactivated(revokeAll)
onBeforeUnmount(revokeAll)
</script>

<style scoped>
.image-access {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-block: 10px;
  font-size: 13px;
}

.image-access button {
  padding: 4px 10px;
  overflow-wrap: anywhere;
  color: inherit;
  cursor: pointer;
  background: transparent;
  border: 1px solid currentcolor;
  border-radius: 6px;
}
</style>
