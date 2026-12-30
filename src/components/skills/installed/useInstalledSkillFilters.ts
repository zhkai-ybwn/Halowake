import { computed, ref, type Ref } from 'vue'
import { inferSkillStage } from '@/services/skills/skill-catalog-service'
import { findMatchingCatalogSkill } from '@/services/skills/skill-identity'
import type { useSkillsStore } from '@/stores/skills'
import type { useSkillExploreStore } from '@/stores/skill-explore'
import type { AgentSkill, SdlcStage } from '@/types/skills'

export type InstalledFilterKind = 'all' | 'updates' | 'agent' | 'stage' | 'tag'

export interface InstalledFilterState {
  kind: InstalledFilterKind
  value?: string
}

const availableStages: Array<{ key: SdlcStage; label: string }> = [
  { key: 'requirement', label: 'skills.stageRequirement' },
  { key: 'design', label: 'skills.stageDesign' },
  { key: 'coding', label: 'skills.stageCoding' },
  { key: 'testing', label: 'skills.stageTesting' },
  { key: 'delivery', label: 'skills.stageDelivery' },
]

export function useInstalledSkillFilters(
  store: ReturnType<typeof useSkillsStore>,
  exploreStore: ReturnType<typeof useSkillExploreStore>,
  localSearch: Ref<string>,
) {
  const categoryDimension = ref<'agent' | 'sdlc'>('agent')
  const filterState = ref<InstalledFilterState>({ kind: 'all' })

  function setFilter(kind: InstalledFilterKind, value?: string) {
    filterState.value = { kind, value }
  }

  function switchDimension(dim: 'agent' | 'sdlc') {
    categoryDimension.value = dim
    // 切换维度时清除不适用的旧条件，避免隐藏的残留筛选
    if (filterState.value.kind === 'agent' || filterState.value.kind === 'stage') {
      filterState.value = { kind: 'all' }
    }
  }

  const selectedFilter = computed({
    get: () => {
      if (filterState.value.kind === 'all') return 'all'
      if (filterState.value.kind === 'updates') return 'updates'
      return filterState.value.value || 'all'
    },
    set: (val: string) => {
      if (val === 'all') {
        filterState.value = { kind: 'all' }
      } else if (val === 'updates') {
        filterState.value = { kind: 'updates' }
      } else if (exploreStore.allCustomCategories.includes(val)) {
        filterState.value = { kind: 'tag', value: val }
      } else if (categoryDimension.value === 'sdlc' || availableStages.some(s => s.key === val)) {
        filterState.value = { kind: 'stage', value: val }
      } else {
        filterState.value = { kind: 'agent', value: val }
      }
    },
  })
  const sortMode = ref<'recent' | 'name'>('recent')

  // 同一个已安装对象在新目录中可能属于另一个阶段，计数和列表共用当前目录的结果。
  const stageLookup = computed(() => ({
    catalog: exploreStore.catalogSkills,
    cache: new WeakMap<AgentSkill, SdlcStage>(),
  }))

  function getSkillSdlcStage(skill: AgentSkill): SdlcStage {
    const { catalog, cache } = stageLookup.value
    const cached = cache.get(skill)
    if (cached) return cached
    const match = findMatchingCatalogSkill(skill, catalog)
    const stage = match ? match.stage : inferSkillStage(skill.name, skill.description)
    cache.set(skill, stage)
    return stage
  }

  function getCustomTags(skill: AgentSkill | string): string[] {
    return exploreStore.getSkillCustomCategories(skill)
  }

  const stageCounts = computed<Record<string, number>>(() => {
    const counts: Record<string, number> = {}
    store.skills.forEach(s => {
      const st = getSkillSdlcStage(s)
      counts[st] = (counts[st] || 0) + 1
    })
    return counts
  })

  const displaySkills = computed(() => {
    let list = store.skills

    // 1. 过滤分类
    const filter = filterState.value
    if (filter.kind === 'updates') {
      list = list.filter(s => s.hasUpdate)
    } else if (filter.kind === 'agent' && filter.value) {
      const agentVal = filter.value
      list = list.filter(
        s =>
          s.agentType === agentVal ||
          (s.associatedAgents && s.associatedAgents.includes(agentVal))
      )
    } else if (filter.kind === 'stage' && filter.value) {
      const stageVal = filter.value
      list = list.filter(s => getSkillSdlcStage(s) === stageVal)
    } else if (filter.kind === 'tag' && filter.value) {
      const tagVal = filter.value
      list = list.filter(s => getCustomTags(s).includes(tagVal))
    }

    // 2. 搜索查询
    const q = localSearch.value.trim().toLowerCase()
    if (q) {
      list = list.filter(s => {
        const tags = getCustomTags(s).join(' ').toLowerCase()
        return (
          s.name.toLowerCase().includes(q) ||
          s.description.toLowerCase().includes(q) ||
          s.agentLabel.toLowerCase().includes(q) ||
          tags.includes(q)
        )
      })
    }

    return [...list].sort((a, b) => sortMode.value === 'recent'
      ? (b.installedAt || 0) - (a.installedAt || 0) || a.name.localeCompare(b.name)
      : a.name.localeCompare(b.name))
  })

  return {
    availableStages,
    categoryDimension,
    filterState,
    setFilter,
    switchDimension,
    selectedFilter,
    sortMode,
    stageCounts,
    displaySkills,
    getCustomTags,
    getSkillSdlcStage,
  }
}
