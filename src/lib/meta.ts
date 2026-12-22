import type { ContentKind, FlagProfile, Instance, Loader, PackVersion, ProjectHit, ProjectType } from './api'
import { locale, t } from './i18n.svelte'

export const contentKindOf = (type: ProjectType): ContentKind => (type === 'mod' ? 'mods' : type === 'resourcepack' ? 'resourcepacks' : 'shaderpacks')

export function isCompatible(hit: ProjectHit, type: ProjectType, inst: Instance, version?: PackVersion): boolean {
  const fitsVersion = !!version && version.mcVersions.includes(inst.mcVersion)
  const pinned = fitsVersion ? version : undefined
  const games = pinned?.mcVersions ?? hit.gameVersions
  if (games.length && !games.includes(inst.mcVersion)) return false
  if (type !== 'mod') return true
  const accepted = inst.loader === 'quilt' ? ['quilt', 'fabric'] : [inst.loader]
  const known = (pinned?.loaders ?? hit.categories).filter((c) => ['fabric', 'quilt', 'forge', 'neoforge'].includes(c))
  return !known.length || known.some((l) => accepted.includes(l))
}

export const profiles = (): { id: FlagProfile; label: string; hint: string }[] => [
  { id: 'low', label: t('Low usage'), hint: t('Least RAM possible; gives memory back to the system while the game is idle.') },
  { id: 'balanced', label: t('Balanced'), hint: t('G1 tuned for playing: smooth and stable.') },
  { id: 'performance', label: t('Performance'), hint: t('Low-pause ZGC; uses more RAM (Java 17+).') },
  { id: 'none', label: t('None'), hint: t('No extra flags.') },
]

export const loaderNames: Record<Loader, string> = { vanilla: 'Vanilla', fabric: 'Fabric', quilt: 'Quilt', forge: 'Forge', neoforge: 'NeoForge' }

export const profileName = (id: FlagProfile) => profiles().find((p) => p.id === id)?.label ?? id

export const categoryName = (slug: string) => {
  if (slug in loaderNames) return loaderNames[slug as Loader]
  if (slug === 'gui' || slug === 'pbr') return slug.toUpperCase()
  if (slug === 'storage') return t('Item storage')
  const words = slug.replace(/-/g, ' ')
  return t(words.charAt(0).toUpperCase() + words.slice(1))
}

export const decimal = (n: number, max = 1, min = 0) => n.toLocaleString(locale(), { minimumFractionDigits: min, maximumFractionDigits: max })

export const formatMemory = (mb: number) => (mb < 1024 ? `${mb} MB` : `${decimal(mb / 1024)} GB`)

export function formatBytes(n: number): string {
  if (n >= 1 << 30) return `${decimal(n / (1 << 30), 1, 1)} GB`
  if (n >= 1 << 20) return `${decimal(n / (1 << 20), 1, 1)} MB`
  return `${Math.max(1, Math.round(n / 1024))} KB`
}

export function formatDuration(secs: number): string {
  if (secs < 60) return '0 min'
  const h = Math.floor(secs / 3600)
  const m = Math.floor((secs % 3600) / 60)
  return h ? `${h} h${m ? ` ${m} min` : ''}` : `${m} min`
}

export function relativeTime(ms: number): string {
  const min = Math.round((Date.now() - ms) / 60000)
  if (min < 1) return t('now')
  if (min < 60) return t('{n} min ago', { n: min })
  const h = Math.round(min / 60)
  if (h < 24) return t('{n} h ago', { n: h })
  const d = Math.round(h / 24)
  return d < 30 ? t('{n} d ago', { n: d }) : new Date(ms).toLocaleDateString(locale(), { day: 'numeric', month: 'short' })
}
