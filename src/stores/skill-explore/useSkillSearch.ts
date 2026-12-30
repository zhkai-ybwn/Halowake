import { computed, onScopeDispose, ref, watch, type Ref } from 'vue'
import { isRevisionMatching } from '@/services/skills/registry-cache'
import { searchSkillRegistry } from '@/services/skills/skill-catalog-service'
import { resolveStableCatalogKey } from '@/services/skills/skill-identity'
import type { CatalogSkill, SdlcStage, SkillSearchMatchReason, SkillSearchMatchTier } from '@/types/skills'
import { skillCategoryLabel } from '@/utils/skill-category-label'
import { expandSearchTerms } from '@/utils/skill-synonyms'

const SEARCH_DEBOUNCE_MS = 150

interface SearchCatalog {
  catalogSkills: Ref<CatalogSkill[]>
  catalogRevision: Ref<number>
  snapshotVersion: Ref<string | null>
  starredIds: Ref<Set<string>>
  userCustomCategories: Ref<Record<string, string[]>>
  decorateSkills: (skills: CatalogSkill[]) => CatalogSkill[]
  isSkillStarred: (skill: CatalogSkill) => boolean
  getSkillCustomCategories: (skill: CatalogSkill) => string[]
}

export function useSkillSearch(catalog: SearchCatalog) {
  const {
    catalogSkills,
    catalogRevision,
    snapshotVersion,
    starredIds,
    userCustomCategories,
    decorateSkills,
    isSkillStarred,
    getSkillCustomCategories,
  } = catalog

  // 探索页面的过滤与搜索
  const searchQuery = ref('')
  const selectedStage = ref<SdlcStage | 'all' | 'starred' | string>('all')
  const selectedCategory = ref<string>('all')
  const activeSort = ref<'relevance' | 'popular' | 'name'>('relevance')

  // v3.2 FTS5 搜索状态、命中层级（exact / general_fallback / none）、回退提示与单技能匹配依据
  const isSearching = ref(false)
  const searchMatchTier = ref<SkillSearchMatchTier>('browse')
  const searchFallbackNotice = ref<string | null>(null)
  const usedFallbackEngine = ref(false)
  const searchElapsedMs = ref(0)
  const totalMatched = ref(0)
  const hasMore = ref(false)
  const isTruncated = ref(false)
  const ftsSearchSkills = ref<CatalogSkill[] | null>(null)
  const skillMatchReasons = ref<Record<string, SkillSearchMatchReason>>({})
  const skillSearchScores = ref<Record<string, number>>({})

  let searchRequestSeq = 0
  let searchDebounceTimer: ReturnType<typeof setTimeout> | null = null
  let disposed = false

  const isLoadingMore = ref(false)
  const loadMoreError = ref<string | null>(null)
  let loadMoreRequestSeq = 0

  // 构建截断前生效的阶段与自定义集合过滤参数
  function resolveBackendStageAndAllowedIds(): {
    stage: string | null
    allowedIds: string[] | null
  } {
    const currentStage = selectedStage.value
    if (currentStage === 'all') {
      return { stage: null, allowedIds: null }
    }
    if (currentStage === 'starred') {
      const allowed = new Set<string>(starredIds.value)
      for (const s of catalogSkills.value) {
        if (isSkillStarred(s)) allowed.add(s.id)
      }
      return { stage: null, allowedIds: Array.from(allowed) }
    }
    if (['requirement', 'design', 'coding', 'testing', 'delivery'].includes(currentStage)) {
      return { stage: currentStage, allowedIds: null }
    }
    const matchingCustomIds = new Set<string>()
    for (const [id, tags] of Object.entries(userCustomCategories.value)) {
      if (tags.includes(currentStage)) {
        matchingCustomIds.add(resolveStableCatalogKey(id, catalogSkills.value))
      }
    }
    return { stage: null, allowedIds: Array.from(matchingCustomIds) }
  }

  function resolveBackendCategory(): string | null {
    const cat = selectedCategory.value.trim()
    return cat && cat !== 'all' ? cat : null
  }

  // 保留现有前端搜索作为回退实现（当后端搜索异常或纯前端环境运行时无缝恢复）
  function runLegacyLocalSearch(): CatalogSkill[] {
    let result = catalogSkills.value

    if (selectedCategory.value !== 'all') {
      result = result.filter(s => s.category === selectedCategory.value)
    }

    if (selectedStage.value === 'starred') {
      result = result.filter(s => isSkillStarred(s))
    } else if (['requirement', 'design', 'coding', 'testing', 'delivery'].includes(selectedStage.value)) {
      result = result.filter(s => s.stage === selectedStage.value)
    } else if (selectedStage.value !== 'all') {
      result = result.filter(s => {
        const customTags = getSkillCustomCategories(s)
        return customTags.includes(selectedStage.value)
      })
    }

    const expandedGroups = expandSearchTerms(searchQuery.value)
    if (expandedGroups.length) {
      result = result.filter(s => {
        const customTags = getSkillCustomCategories(s)
        const searchable = [
          s.name,
          s.titleZh,
          s.description,
          s.category,
          skillCategoryLabel(s.category),
          s.author.name,
          s.gitUrl,
          s.subPath || '',
          s.usageGuide?.summary || '',
          s.usageGuide?.trigger || '',
          ...(s.usageGuide?.steps || []),
          ...s.tags,
          ...customTags,
        ]
          .join(' ')
          .toLowerCase()
        return expandedGroups.every(group => group.some(term => searchable.includes(term)))
      })
    }

    totalMatched.value = result.length
    hasMore.value = false
    isTruncated.value = false
    return result
  }

  // 执行后端 v3.2 FTS5 + 字段权威度搜索（带序列号竞态保护与异常回退）
  async function executeBackendSearch(seq: number) {
    const query = searchQuery.value.trim()
    if (!query) {
      if (seq === searchRequestSeq) {
        isSearching.value = false
        ftsSearchSkills.value = null
        searchMatchTier.value = 'browse'
        searchFallbackNotice.value = null
        usedFallbackEngine.value = false
        skillMatchReasons.value = {}
        skillSearchScores.value = {}
        totalMatched.value = 0
        hasMore.value = false
        isTruncated.value = false
      }
      return
    }

    const { stage, allowedIds } = resolveBackendStageAndAllowedIds()
    const category = resolveBackendCategory()
    try {
      const activeRevision = snapshotVersion.value || (catalogRevision.value ? String(catalogRevision.value) : null)
      const response = await searchSkillRegistry({
        query,
        stage,
        category,
        allowedIds,
        projectTechStack: [],
        sort: activeSort.value,
        catalogRevision: activeRevision,
        limit: 500,
      })

      // 丢弃过期请求的乱序响应，严格保证结果与最新输入一致
      if (seq !== searchRequestSeq) {
        return
      }

      // 如果响应包含 catalogRevision 且与本地期望版本不一致，丢弃该陈旧响应并根据重试规则恢复
      if (
        response.catalogRevision &&
        activeRevision &&
        !isRevisionMatching(response.catalogRevision, activeRevision, catalogRevision.value)
      ) {
        console.warn(`Catalog revision mismatch: expected ${activeRevision}, got ${response.catalogRevision}`)
        // 清理旧搜索结果，防止陈旧数据泄漏
        ftsSearchSkills.value = null
        if (seq === searchRequestSeq) {
          isSearching.value = false
          searchFallbackNotice.value = '技能目录已在后台更新，请刷新重试'
        }
        return
      }

      if (response.catalogRevision) {
        snapshotVersion.value = response.catalogRevision
      }

      const reasons: Record<string, SkillSearchMatchReason> = {}
      const scores: Record<string, number> = {}
      const skills: CatalogSkill[] = []

      for (const hit of response.hits) {
        reasons[hit.id] = hit.matchReason
        scores[hit.id] = hit.score
        skills.push(hit.skill)
      }

      skillMatchReasons.value = reasons
      skillSearchScores.value = scores
      ftsSearchSkills.value = decorateSkills(skills)
      searchMatchTier.value = response.matchTier
      searchFallbackNotice.value = response.fallbackNotice ?? null
      usedFallbackEngine.value = response.usedFallbackEngine
      searchElapsedMs.value = response.elapsedMs
      totalMatched.value = response.totalMatched
      hasMore.value = response.hasMore ?? false
      isTruncated.value = response.isTruncated ?? false
      if (seq === searchRequestSeq) {
        isSearching.value = false
      }
    } catch (error) {
      if (seq !== searchRequestSeq) {
        return
      }
      console.warn('v3.2 FTS5 search failed, falling back to local search:', error)
      ftsSearchSkills.value = null
      usedFallbackEngine.value = true
      const fallbackHits = runLegacyLocalSearch()
      totalMatched.value = fallbackHits.length
      hasMore.value = false
      isTruncated.value = false
      searchMatchTier.value = fallbackHits.length > 0 ? 'general_fallback' : 'none'
      searchFallbackNotice.value =
        fallbackHits.length > 0 ? '后端索引暂不可用，已自动切换至本地回退搜索' : null
      skillMatchReasons.value = {}
      skillSearchScores.value = {}
      if (seq === searchRequestSeq) {
        isSearching.value = false
      }
    }
  }

  let pendingTargetCount: number | null = null
  let activeLoadMorePromise: Promise<boolean> | null = null

  async function loadMoreSearchResults(targetCount?: number): Promise<boolean> {
    if (disposed || !hasMore.value) return false
    const query = searchQuery.value.trim()
    if (!query) return false

    if (targetCount !== undefined) {
      pendingTargetCount = targetCount
    }

    if (isLoadingMore.value && activeLoadMorePromise) {
      return activeLoadMorePromise
    }

    const seq = ++loadMoreRequestSeq
    const searchSeq = searchRequestSeq
    isLoadingMore.value = true
    loadMoreError.value = null

    const run = async (): Promise<boolean> => {
      try {
        while (hasMore.value) {
          if (seq !== loadMoreRequestSeq || searchSeq !== searchRequestSeq) {
            return false
          }
          const currentHits = ftsSearchSkills.value || []
          const offset = currentHits.length
          if (totalMatched.value > 0 && offset >= totalMatched.value) {
            hasMore.value = false
            break
          }
          const effectiveTarget = pendingTargetCount ?? targetCount
          if (effectiveTarget !== undefined && offset >= effectiveTarget) {
            break
          }

          const remainingToTarget =
            effectiveTarget !== undefined ? effectiveTarget - offset : 500
          const limit = Math.max(24, Math.min(remainingToTarget, 2000))

          const { stage, allowedIds } = resolveBackendStageAndAllowedIds()
          const category = resolveBackendCategory()
          const activeRevision =
            snapshotVersion.value || (catalogRevision.value ? String(catalogRevision.value) : null)

          const response = await searchSkillRegistry({
            query,
            stage,
            category,
            allowedIds,
            projectTechStack: [],
            sort: activeSort.value,
            catalogRevision: activeRevision,
            offset,
            limit,
          })

          if (seq !== loadMoreRequestSeq || searchSeq !== searchRequestSeq) {
            return false
          }

          // 校验版本是否兼容匹配，不能将不同代际数据追加到同一集合
          if (
            response.catalogRevision &&
            activeRevision &&
            !isRevisionMatching(response.catalogRevision, activeRevision, catalogRevision.value)
          ) {
            console.warn('loadMoreSearchResults: revision changed during pagination, aborting append')
            hasMore.value = false
            return false
          }

          if (response.hits.length === 0) {
            hasMore.value = false
            break
          }

          const reasons = { ...skillMatchReasons.value }
          const scores = { ...skillSearchScores.value }
          const newSkills: CatalogSkill[] = []
          const existingIdSet = new Set((ftsSearchSkills.value || []).map(s => s.id))

          for (const hit of response.hits) {
            if (!existingIdSet.has(hit.id)) {
              existingIdSet.add(hit.id)
              reasons[hit.id] = hit.matchReason
              scores[hit.id] = hit.score
              newSkills.push(hit.skill)
            }
          }

          skillMatchReasons.value = reasons
          skillSearchScores.value = scores
          ftsSearchSkills.value = [...(ftsSearchSkills.value || []), ...decorateSkills(newSkills)]
          totalMatched.value = response.totalMatched
          hasMore.value = response.hasMore ?? false
          isTruncated.value = response.isTruncated ?? false

          const currentTarget = pendingTargetCount ?? targetCount
          if (currentTarget === undefined || (ftsSearchSkills.value?.length || 0) >= currentTarget) {
            break
          }
        }
        return true
      } catch (error) {
        if (seq === loadMoreRequestSeq && searchSeq === searchRequestSeq) {
          loadMoreError.value = error instanceof Error ? error.message : String(error)
          console.warn('loadMoreSearchResults failed:', error)
        }
        return false
      } finally {
        if (seq === loadMoreRequestSeq && searchSeq === searchRequestSeq) {
          isLoadingMore.value = false
          pendingTargetCount = null
          activeLoadMorePromise = null
        }
      }
    }

    activeLoadMorePromise = run()
    return activeLoadMorePromise
  }

  function invalidateSearch() {
    if (searchDebounceTimer !== null) {
      clearTimeout(searchDebounceTimer)
      searchDebounceTimer = null
    }

    loadMoreRequestSeq++
    pendingTargetCount = null
    activeLoadMorePromise = null
    isLoadingMore.value = false
    loadMoreError.value = null

    searchRequestSeq++
  }

  onScopeDispose(() => {
    disposed = true
    invalidateSearch()
    isSearching.value = false
  })

  function scheduleSearch(immediate = false) {
    // 目录初始化或同步也可能在 Store 销毁后才返回。
    if (disposed) return
    invalidateSearch()
    const seq = searchRequestSeq
    const query = searchQuery.value.trim()

    if (!query) {
      isSearching.value = false
      ftsSearchSkills.value = null
      searchMatchTier.value = 'browse'
      searchFallbackNotice.value = null
      usedFallbackEngine.value = false
      skillMatchReasons.value = {}
      skillSearchScores.value = {}
      totalMatched.value = 0
      hasMore.value = false
      isTruncated.value = false
      return
    }

    isSearching.value = true
    if (immediate) {
      void executeBackendSearch(seq)
    } else {
      searchDebounceTimer = setTimeout(() => {
        searchDebounceTimer = null
        void executeBackendSearch(seq)
      }, SEARCH_DEBOUNCE_MS)
    }
  }

  // 监听搜索词变化（150ms 防抖 + 取消旧请求）
  watch(searchQuery, () => {
    scheduleSearch(false)
  })

  // 监听阶段/分类/排序切换：若处于搜索态则立即触发重新检索（截断前过滤）
  watch([selectedStage, selectedCategory, activeSort], () => {
    loadMoreError.value = null
    if (searchQuery.value.trim()) {
      scheduleSearch(true)
    }
  })

  function clearDiscoveryFilters() {
    searchQuery.value = ''
    selectedCategory.value = 'all'
    selectedStage.value = 'all'
    activeSort.value = 'relevance'
    loadMoreError.value = null
  }

  const filteredSkills = computed(() => {
    // 若存在活跃搜索词且后端 v3.2 检索引擎已返回结果，直接使用已按截断前过滤与字段权威度排序的结果
    if (searchQuery.value.trim() && ftsSearchSkills.value !== null) {
      return ftsSearchSkills.value
    }
    return runLegacyLocalSearch()
  })

  function getSkillMatchReason(skillId: string): SkillSearchMatchReason | undefined {
    if (!searchQuery.value.trim()) return undefined
    return skillMatchReasons.value[skillId]
  }

  function getSkillSearchScore(skillId: string): number | undefined {
    if (!searchQuery.value.trim()) return undefined
    return skillSearchScores.value[skillId]
  }

  return {
    scheduleSearch,
    searchQuery,
    selectedStage,
    selectedCategory,
    activeSort,
    isSearching,
    searchMatchTier,
    searchFallbackNotice,
    usedFallbackEngine,
    searchElapsedMs,
    ftsSearchSkills,
    skillMatchReasons,
    skillSearchScores,
    getSkillMatchReason,
    getSkillSearchScore,
    filteredSkills,
    totalMatched,
    hasMore,
    isTruncated,
    clearDiscoveryFilters,
    isLoadingMore,
    loadMoreError,
    loadMoreSearchResults,
  }
}
