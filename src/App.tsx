import { useEffect, useMemo, useRef, useState, useCallback } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  command,
  destroy,
  getProperty,
  init as initMpv,
  listenEvents,
  observeProperties,
  setProperty,
  setVideoMarginRatio,
} from 'tauri-plugin-libmpv-api'
import { UI_LANGUAGES, translate, type UiLanguage } from './i18n'
import './App.css'

type AppConfig = {
  maxResults: number
  maxResolution: string
  sourceSubtitleLang: string
  targetSubtitleLang: string
  playerMode: string
  externalPlayerPaths: Record<string, string>
  uiLanguage: UiLanguage
  subtitleBackgroundOpacity: number
  performanceMode: string
  fontFamily: string
  subtitleFontFamily?: string
  subtitleFontSize?: number
  subtitleColor?: string
  subtitleBgColor?: string
  environmentChecked?: boolean
}

type SubtitleResult = { ok: boolean; srt: string; source: string; target: string }
type PlayResult = { player: string; command: string }

type StreamResult = {
  path: string
  audio_url: string | null
  user_agent: string | null
  subtitles: Array<{ language: string; name: string; path: string }>
}

type CheckItem = { name: string; ok: boolean; detail: string }
type EnvironmentReport = {
  packages: CheckItem[]
  package_count: string
  ytdlp: CheckItem
  libmpv: CheckItem
  external_players: CheckItem[]
  cpu: string
  recommended: string
}

type VideoInfo = {
  codec?: string
  width?: number
  height?: number
  fps?: number
  format?: string
  bitrate?: number
}
type AudioInfo = {
  codec?: string
  channels?: number
  samplerate?: number
  format?: string
  bitrate?: number
  language?: string
}
type MediaInfo = {
  video?: VideoInfo
  audio?: AudioInfo
  duration?: number
  bitrate?: number
}

type VideoCard = {
  ID: string
  標題: string
  簡介: string
  頻道: string
  時長: string
  縮圖: string
}

type SearchResult = {
  keyword: string
  total_results: number
  elapsed_seconds: number
  videos: VideoCard[]
}

const RESOLUTIONS = ['auto', '1080p', '720p', '480p', '360p']
const SUB_LANGS = ['auto_detect', 'zh-TW', 'zh-CN', 'en', 'ja', 'ko', 'es', 'de', 'fr']
const PLAYER_MODES = ['internal_libmpv', 'external_pot_player', 'external_mpv', 'external_vlc']

const FONT_STACKS: Record<string, string> = {
  system: 'system-ui, -apple-system, "Segoe UI", "Microsoft JhengHei", "Microsoft YaHei", sans-serif',
  jhenghei: '"Microsoft JhengHei", sans-serif',
  yahei: '"Microsoft YaHei", sans-serif',
  noto: '"Noto Sans CJK TC", "Noto Sans CJK SC", "Noto Sans TC", sans-serif',
  yugothic: '"Yu Gothic UI", "Meiryo", "MS Gothic", sans-serif',
  arial: 'Arial, sans-serif',
}
const LEGACY_FONTS: Record<string, string> = {
  jhenghei: '微軟正黑體', yahei: '微軟雅黑', noto: '思源黑體',
  yugothic: 'Yu Gothic', arial: 'Arial',
}

function resolutionLabel(value: string, t: (k: string) => string) {
  const map: Record<string, string> = {
    auto: 'auto', '1080p': 'p1080', '720p': 'p720', '480p': 'p480', '360p': 'p360',
  }
  return t(map[value] ?? 'auto')
}

function subtitleLabel(value: string, t: (k: string) => string) {
  const map: Record<string, string> = {
    auto_detect: 'autoDetect',
    'zh-TW': 'traditionalChinese',
    'zh-CN': 'simplifiedChinese',
    en: 'english', ja: 'japanese', ko: 'korean', es: 'spanish', de: 'german', fr: 'french',
  }
  return t(map[value] ?? 'autoDetect')
}

function playerLabel(value: string, t: (k: string) => string) {
  const map: Record<string, string> = {
    internal_libmpv: 'internalPlayer',
    external_pot_player: 'potplayer',
    external_mpv: 'mpv',
    external_vlc: 'vlc',
  }
  return t(map[value] ?? 'internalPlayer')
}

function performanceLabel(value: string, t: (k: string) => string) {
  const map: Record<string, string> = {
    auto: 'performanceAuto', high: 'performanceHigh',
    medium: 'performanceMedium', low: 'performanceLow',
  }
  return t(map[value] ?? 'performanceAuto')
}

function formatDuration(seconds: number): string {
  const h = Math.floor(seconds / 3600)
  const m = Math.floor((seconds % 3600) / 60)
  const s = Math.floor(seconds % 60)
  if (h > 0) return `${h}:${m.toString().padStart(2, '0')}:${s.toString().padStart(2, '0')}`
  return `${m}:${s.toString().padStart(2, '0')}`
}

export default function App() {
  const [config, setConfig] = useState<AppConfig | null>(null)
  const [draft, setDraft] = useState<AppConfig | null>(null)
  const [history, setHistory] = useState<string[]>([])
  const [keyword, setKeyword] = useState('')
  const [showHistory, setShowHistory] = useState(false)
  const [notice, setNotice] = useState('')
  const [view, setView] = useState<'main' | 'settings' | 'player'>('main')
  const [current, setCurrent] = useState<VideoCard | null>(null)
  const [preparing, setPreparing] = useState(false)
  const [prepSeconds, setPrepSeconds] = useState(0)
  const prepTimerRef = useRef<number | null>(null)
  const searchBoxRef = useRef<HTMLDivElement | null>(null)
  const unlistenRef = useRef<(() => void) | null>(null)

  let _saveResultsTimer: number | null = null
  const saveSearchResults = useCallback((res: SearchResult | null) => {
    try {
      if (_saveResultsTimer) clearTimeout(_saveResultsTimer)
      _saveResultsTimer = window.setTimeout(() => {
        try { localStorage.setItem('ytdual-search-results', JSON.stringify(res)) } catch { /* ignore */ }
      }, 500)
    } catch { /* ignore */ }
  }, [])

  const [results, setResults] = useState<SearchResult | null>(() => {
    try {
      const raw = localStorage.getItem('ytdual-search-results')
      if (raw) {
        const parsed = JSON.parse(raw) as SearchResult
        if (parsed && parsed.videos?.length > 0) return parsed
      }
    } catch { /* ignore */ }
    return null
  })
  const lastRequestIdRef = useRef(0)
  const [searching, setSearching] = useState(false)
  const [envReport, setEnvReport] = useState<EnvironmentReport | null>(null)
  const [fonts, setFonts] = useState<string[]>([])
  const [mediaInfo, setMediaInfo] = useState<MediaInfo | null>(null)
  const [showMediaInfo, setShowMediaInfo] = useState(false)

// Internal player state
  const _videoRef = useRef<HTMLDivElement>(null)
  const mpvInitialized = useRef(false)
  const [streamResult, setStreamResult] = useState<StreamResult | null>(null)
  const streamResultRef = useRef<StreamResult | null>(null)
  const [_error, _setError] = useState('')
  const [_loading, _setLoading] = useState(true)
  const [_playing, _setPlaying] = useState(false)
  const [internalFailed, setInternalFailed] = useState(false)
  const [_timePos, _setTimePos] = useState(0)
  const [_duration, _setDuration] = useState(0)
  const [videoSeen, setVideoSeen] = useState(false)
  const [videoReady, setVideoReady] = useState(false)
  const videoSeenRef = useRef(false)
  const [_videoReady, _setVideoReady] = useState(false)
  const [_videoEnded, _setVideoEnded] = useState(false)
  const [isPaused, setIsPaused] = useState(false)
  const [subOn, setSubOn] = useState(true)
  const [subLoading, setSubLoading] = useState(false)
  const [audioDelay, setAudioDelay] = useState(0)
  const [subLoadingSec, setSubLoadingSec] = useState(0)
  const [fontDropdownOpen, setFontDropdownOpen] = useState(false)
  const [subFont, setSubFont] = useState<string>(() => {
    try {
      const raw = localStorage.getItem('ytdual-sub-font')
      if (raw) return raw
    } catch { /* localStorage unavailable */ }
    return config?.subtitleFontFamily ?? draft?.subtitleFontFamily ?? 'Sans'
  })
  const [subFontDropdownOpen, setSubFontDropdownOpen] = useState(false)
  const [subSize, setSubSize] = useState<number>(() => {
    try {
      const raw = localStorage.getItem('ytdual-sub-size')
      if (raw) return Number(raw) || 40
    } catch { /* localStorage unavailable */ }
    return config?.subtitleFontSize ?? draft?.subtitleFontSize ?? 40
  })
  const [subColor, setSubColor] = useState<string>(() => {
    try {
      const raw = localStorage.getItem('ytdual-sub-color')
      if (raw) return raw
    } catch { /* localStorage unavailable */ }
    return config?.subtitleColor ?? draft?.subtitleColor ?? '#ffffff'
  })
  const [subBgColor, setSubBgColor] = useState<string>(() => {
    try {
      const raw = localStorage.getItem('ytdual-sub-bg-color')
      if (raw) return raw
    } catch { /* localStorage unavailable */ }
    return config?.subtitleBgColor ?? draft?.subtitleBgColor ?? '#000000'
  })
  const [subPos, setSubPos] = useState<number>(() => {
    try {
      const raw = localStorage.getItem('ytdual-sub-pos')
      if (raw) return Number(raw) || 95
    } catch { /* localStorage unavailable */ }
    return 95
  })
  const [subBgOpacity, setSubBgOpacity] = useState<number>(() => {
    try {
      const raw = localStorage.getItem('ytdual-sub-bg-opacity')
      if (raw) return Number(raw) || 50
    } catch { /* localStorage unavailable */ }
    return 50
  })
  const [showSubSettings, setShowSubSettings] = useState(false)
  const srtReadyRef = useRef<string | null>(null)
  const headerRef = useRef<HTMLElement | null>(null)
  const controlRef = useRef<HTMLElement | null>(null)
  const fontDropdownRef = useRef<HTMLDivElement | null>(null)
  const [_controlsCollapsed, _setControlsCollapsed] = useState(false)
  const collapseTimer = useRef<number | null>(null)
  const _scheduleControlsCollapse = useCallback(() => {
    if (collapseTimer.current !== null) window.clearTimeout(collapseTimer.current)
    collapseTimer.current = window.setTimeout(() => _setControlsCollapsed(true), 1500)
  }, [])
  const _expandControls = useCallback(() => {
    if (collapseTimer.current !== null) window.clearTimeout(collapseTimer.current)
    collapseTimer.current = null
    _setControlsCollapsed(false)
  }, [])
  const lastSeekRef = useRef<number>(0)
  const prevEof = useRef(false)
  const hasTriggeredNext = useRef(false)
  const fallbackTimer = useRef<number | null>(null)
  const videoCheckTimer = useRef<number | null>(null)
  const audioAttached = useRef(false)
  const subsAttached = useRef(false)
  const fileLoadedDone = useRef(false)
  const subRetryTimer = useRef<number | null>(null)

  useEffect(() => {
    Promise.all([
      invoke<AppConfig>('get_config'),
      invoke<string[]>('get_history'),
      invoke<string[]>('get_system_fonts'),
    ])
      .then(([cfg, hist, fontList]) => {
        setConfig(cfg)
        setHistory(hist)
        setFonts(fontList)
      })
      .catch((e) => setNotice(String(e)))
      .finally(() => {
        requestAnimationFrame(() => {
          void getCurrentWindow().show()
        })
      })
  }, [])

  // 字幕載入計時器：顯示讀秒
  useEffect(() => {
    let timer: number | null = null
    if (subLoading) {
      setSubLoadingSec(0)
      timer = window.setInterval(() => setSubLoadingSec(s => s + 1), 1000)
    }
    return () => { if (timer) clearInterval(timer) }
  }, [subLoading])

  useEffect(() => {
    function onPointerDown(event: MouseEvent) {
      if (searchBoxRef.current && !searchBoxRef.current.contains(event.target as Node)) {
        setShowHistory(false)
      }
      if (fontDropdownRef.current && !fontDropdownRef.current.contains(event.target as Node)) {
        setFontDropdownOpen(false)
      }
    }
    document.addEventListener('mousedown', onPointerDown)
    return () => document.removeEventListener('mousedown', onPointerDown)
  }, [])

  function startPrep() {
    setPrepSeconds(0)
    setPreparing(true)
    prepTimerRef.current = window.setInterval(() => {
      setPrepSeconds((s) => s + 1)
    }, 1000)
  }

  function stopPrep() {
    if (prepTimerRef.current !== null) {
      window.clearInterval(prepTimerRef.current)
      prepTimerRef.current = null
    }
    setPreparing(false)
  }

  const lang = draft?.uiLanguage ?? config?.uiLanguage ?? 'zh-TW'
  const t = useMemo(() => (key: string) => translate(lang, key), [lang])

  const storedFont = draft?.fontFamily ?? config?.fontFamily ?? 'system'
  const activeFont = storedFont === 'system' ? 'system' : (LEGACY_FONTS[storedFont] ?? storedFont)
  const fontStack = activeFont === 'system'
    ? FONT_STACKS.system
    : `'${activeFont.replace(/'/g, "\\'")}', ${FONT_STACKS.system}`
  useEffect(() => {
    document.documentElement.style.setProperty('--app-font', fontStack)
    document.body.style.fontFamily = fontStack
  }, [fontStack])

  useEffect(() => {
    if (!draft) return
    updateDraft('subtitleFontFamily', subFont)
    updateDraft('subtitleFontSize', subSize)
    updateDraft('subtitleColor', subColor)
    updateDraft('subtitleBgColor', subBgColor)
  }, [subFont, subSize, subColor, subBgColor, draft, updateDraft])

  // 字幕樣式跨啟動保存（localStorage），APP 重啟後不重置
  useEffect(() => {
    try {
      localStorage.setItem('ytdual-sub-font', subFont)
      localStorage.setItem('ytdual-sub-size', String(subSize))
      localStorage.setItem('ytdual-sub-color', subColor)
      localStorage.setItem('ytdual-sub-bg-color', subBgColor)
      localStorage.setItem('ytdual-sub-pos', String(subPos))
      localStorage.setItem('ytdual-sub-bg-opacity', String(subBgOpacity))
    } catch {
      /* localStorage unavailable */
    }
  }, [subFont, subSize, subColor, subBgColor, subPos, subBgOpacity])

  useEffect(() => {
    if (!mpvInitialized.current) return
    void setProperty('sub', subOn ? 1 : 0).catch((e) => void log(`sub set failed: ${e}`))
    // sub-back-color: AARRGGBB format (alpha first)
    const alpha = Math.round((subBgOpacity / 100) * 255).toString(16).padStart(2, '0')
    void setProperty('sub-back-color', `#${alpha}000000`).catch((e) => void log(`sub-back-color set failed: ${e}`))
  }, [subPos, subOn, subBgOpacity])

  /** 將字體大小/顏色/背景推到 mpv（字幕掛載後才能設） */
  const applySubStyle = async () => {
    if (!mpvInitialized.current) return
    try {
      await command('set', ['sub-font', subFont])
      await command('set', ['sub-font-size', subSize])
      await command('set', ['sub-color', subColor])
      await command('set', ['sub-pos', subPos])
      // sub-back-color: AARRGGBB，alpha 在前，使用設定的背景色 + 透明度
      const alpha = Math.round((subBgOpacity / 100) * 255).toString(16).padStart(2, '0')
      await command('set', ['sub-border-style', 'background-box'])
      await command('set', ['sub-back-color', `#${alpha}${subBgColor.replace('#', '')}`])
      await log(`Subtitle style applied: font=${subFont} size=${subSize} color=${subColor} bg=${subBgColor}`)
    } catch (e) {
      await log(`applySubStyle failed: ${String(e)}`)
    }
  }

  // 使用者調整字幕樣式時立即推到播放器
  useEffect(() => {
    if (!mpvInitialized.current) return
    void applySubStyle()
  }, [subFont, subSize, subColor, subPos, subBgColor, subBgOpacity])

  function openSettings() {
    if (!config) return
    setDraft({ ...config })
    setView('settings')
    setNotice('')
    if (!config.environmentChecked) {
      invoke<EnvironmentReport>('check_environment')
        .then(async (report) => {
          setEnvReport(report)
          const updated = { ...config, environmentChecked: true }
          setConfig(updated)
          setDraft(updated)
          try {
            await invoke('update_config', { config: updated })
          } catch {
            /* keep in-memory state even if save fails */
          }
        })
        .catch((e) => setNotice(String(e)))
    }
  }

  async function recheck() {
    try {
      setEnvReport(await invoke<EnvironmentReport>('check_environment'))
      if (config && !config.environmentChecked) {
        const updated = { ...config, environmentChecked: true }
        setConfig(updated)
        setDraft(updated)
        await invoke('update_config', { config: updated })
      }
    } catch (e) {
      setNotice(String(e))
    }
  }

  async function saveAndLeave() {
    if (!draft) return
    try {
      await invoke('update_config', { config: draft })
      setConfig(draft)
      setView('main')
      setNotice(t('saved'))
    } catch (e) {
      setNotice(String(e))
    }
  }

  function updateDraft<K extends keyof AppConfig>(key: K, value: AppConfig[K]) {
    setDraft((prev) => (prev ? { ...prev, [key]: value } : prev))
  }

  async function recordKeyword() {
    const value = keyword.trim()
    if (!value || searching || !config) return
    setSearching(true)
    setNotice('')
    try {
      const result = await invoke<SearchResult>('search_youtube', {
        keyword: value,
        maxResults: config.maxResults,
      })
      setResults(result)
      saveSearchResults(result)
      setHistory(await invoke<string[]>('add_search_history', { keyword: value }))
      setKeyword('')
      setShowHistory(false)
      if (result.total_results === 0) setNotice(t('noResults'))
    } catch (e) {
      setNotice(`${t('searchFailed')}: ${String(e)}`)
    } finally {
      setSearching(false)
    }
  }

  async function removeOne(value: string) {
    try {
      setHistory(await invoke<string[]>('remove_search_history', { keyword: value }))
    } catch (e) {
      setNotice(String(e))
    }
  }

  async function clearAll() {
    try {
      setHistory(await invoke<string[]>('clear_search_history'))
      setNotice(t('saved'))
    } catch (e) {
      setNotice(String(e))
    }
  }

  async function stopPlayback() {
    unlistenRef.current?.()
    unlistenRef.current = null
    try {
      await destroy()
    } catch {
      /* mpv may not be initialized */
    }
    setCurrent(null)
    setView('main')
  }

  async function log(message: string) {
    try {
      await invoke('write_log_cmd', { message })
    } catch {
      /* ignore logging errors */
    }
  }

  async function fetchMediaInfo() {
    try {
      const get = async (name: string, format: string) => {
        try {
          return await getProperty(name, format as any)
        } catch {
          return undefined
        }
      }
      const info: MediaInfo = {
        video: {
          codec: (await get('video-codec', 'string')) as string | undefined,
          width: (await get('width', 'int64')) as number | undefined,
          height: (await get('height', 'int64')) as number | undefined,
          fps: (await get('container-fps', 'double')) as number | undefined,
          format: (await get('video-format', 'string')) as string | undefined,
          bitrate: (await get('video-bitrate', 'int64')) as number | undefined,
        },
        audio: {
          codec: (await get('audio-codec', 'string')) as string | undefined,
          channels: (await get('audio-channels', 'int64')) as number | undefined,
          samplerate: (await get('audio-samplerate', 'int64')) as number | undefined,
          format: (await get('audio-format', 'string')) as string | undefined,
          bitrate: (await get('audio-bitrate', 'int64')) as number | undefined,
          language: (await get('audio-params/language', 'string')) as string | undefined,
        },
        duration: (await get('duration', 'double')) as number | undefined,
        bitrate: (await get('bitrate', 'int64')) as number | undefined,
      }
      setMediaInfo(info)
      await log(`Media info: ${JSON.stringify(info)}`)
    } catch (e) {
      await log(`Failed to fetch media info: ${String(e)}`)
    }
  }

  // ========== Helper functions for internal player ==========

  /** Apply video margins based on header/control height */
  const _applyMargins = useCallback(async () => {
    if (!mpvInitialized.current) return
    const wh = window.innerHeight || 1
    const topPx =
      (headerRef.current?.getBoundingClientRect().height ?? 50) +
      (controlRef.current?.getBoundingClientRect().height ?? 40)
    const top = Math.min(0.35, topPx / wh)
    try {
      await setVideoMarginRatio({ top, bottom: 0.02 })
    } catch {
      /* ignore */
    }
  }, [])

  /** Launch external player as fallback */
  const launchExternal = useCallback(async () => {
    if (internalFailed) return
    setInternalFailed(true)
    _setLoading(true)
    _setError('')
    if (mpvInitialized.current) {
      try { await command('stop') } catch {}
      try { await destroy() } catch {}
      mpvInitialized.current = false
    }
    try {
      // 30秒備援：先試 MPV（'2'），MPV 未安裝則降級到設定頁的外部播放器
      const playerCode: Record<string, string> = {
        external_pot_player: '1',
        external_mpv: '2',
        external_vlc: '3',
      }
      const fallbackPlayer = playerCode[config?.playerMode ?? 'internal_libmpv'] ?? '1'
      // 同步順序嘗試：先 MPV，失敗再換設定頁的播放器
      let launched = false
      for (const p of ['2', fallbackPlayer]) {
        try {
          await invoke<PlayResult>('play_external_via_python', {
            videoId: current?.ID ?? '',
            url: `https://www.youtube.com/watch?v=${current?.ID}`,
            player: p,
            sourceLang: config?.sourceSubtitleLang ?? '',
            targetLang: config?.targetSubtitleLang ?? '',
          })
          launched = true
          break
        } catch {
          // 這個播放器不行，繼續下一個
        }
      }
      if (!launched) {
        _setError(`外部播放器啟動失敗：所有候選播放器（MPV + ${config?.playerMode}）皆失敗`)
      }
    } catch (e) {
      _setError(`外部播放器啟動失敗: ${String(e)}`)
    } finally {
      _setLoading(false)
    }
  }, [current, config])

  /** Attach audio and subs after file loaded */
  const attachAudioAndSubs = useCallback(async (srtPath: string | null) => {
    const sr = streamResultRef.current
    if (!sr) return
    const audioUrl = sr.audio_url

    if (audioUrl && !audioAttached.current) {
      try {
        await command('audio-add', [audioUrl, 'select'])
        audioAttached.current = true
        await log('Audio attached via audio-add')
      } catch (e) {
        await log(`audio-add failed: ${String(e)}`)
      }
    }

    // Add subtitle if available (sub-add with 'select' flag auto-selects the track)
    if (srtPath && !subsAttached.current) {
      const subPath = srtPath.replace(/\\/g, '/')
      try {
        await command('sub-add', [subPath, 'select'])
        subsAttached.current = true
        await log('Subtitle attached via sub-add')
        await applySubStyle()
      } catch (e) {
        await log(`sub-add failed: ${String(e)}`)
      }
    }
  }, [])

  /** Mark video as ready (video-reconfig or time-pos > 0) */
  const _markVideoReady = useCallback(() => {
    if (videoSeenRef.current) return
    videoSeenRef.current = true
    setVideoSeen(true)
_setVideoReady(true)
    if (fallbackTimer.current !== null) {
      window.clearTimeout(fallbackTimer.current)
      fallbackTimer.current = null
    }
    if (videoCheckTimer.current !== null) {
      window.clearTimeout(videoCheckTimer.current)
      videoCheckTimer.current = null
    }
  }, [])

  /** Replay current video */
  const _replay = useCallback(async () => {
_setVideoEnded(false)
    setIsPaused(false)
    try {
      await command('seek', [0, 'absolute'])
      await setProperty('pause', false)
    } catch {
      if (streamResult) {
        void command('loadfile', [streamResult.path, 'replace']).catch(() => {})
      }
    }
  }, [streamResult])

  /** Toggle play/pause using setProperty for boolean */
  const _togglePause = useCallback(async () => {
    let currentPause: boolean
    try {
      const p = await getProperty('pause', 'flag')
      currentPause = p === true
    } catch {
      currentPause = isPaused
    }
    const wantPause = !currentPause
    try {
      await setProperty('pause', wantPause)
      setIsPaused(wantPause)
    } catch {
      setIsPaused(wantPause)
    }
  }, [isPaused])

  /** Toggle subtitle on/off */
  const _toggleSub = useCallback(async () => {
    setSubOn((prev) => {
      const next = !prev
      void command('set', ['sub', next ? 1 : 0]).catch(() => {})
      if (next) {
        void setProperty('sid', 1).catch(() => {})
      }
      return next
    })
  }, [])

  async function playVideo(video: VideoCard) {
    if (!config) return
    setNotice('')
    setCurrent(video)
    startPrep()
    const url = `https://www.youtube.com/watch?v=${video.ID}`

    try {
      if (config.playerMode !== 'internal_libmpv') {
        const playerCode: Record<string, string> = {
          external_pot_player: '1',
          external_mpv: '2',
          external_vlc: '3',
        }
        try {
          setView('player')
          const result = await invoke<PlayResult>('play_external_via_python', {
            videoId: video.ID,
            url,
            player: playerCode[config.playerMode] ?? '1',
            sourceLang: config.sourceSubtitleLang,
            targetLang: config.targetSubtitleLang,
          })
          setNotice(`${t('playerStarted')}: ${result.player}`)
        } catch (e) {
          setNotice(`${t('playerFailed')}: ${String(e)}`)
        }
        setCurrent(null)
        stopPrep()
        return
      }

      // Don't wait for subtitle — start player immediately
      let srt: string | null = null

      // Subtitle retry: if srt is ready but not yet attached, try every 2s for up to 30s
      const startSubRetry = () => {
        if (subRetryTimer.current !== null) return
        const tick = async () => {
          if (subsAttached.current) {
            if (subRetryTimer.current !== null) window.clearTimeout(subRetryTimer.current)
            subRetryTimer.current = null
            return
          }
          void attachAudioAndSubs(srt).catch(() => {})
          subRetryTimer.current = window.setTimeout(tick, 2000)
        }
        void tick()
      }

      const subPromise = (async () => {
        try {
          setSubLoading(true)
          await log(`Preparing subtitle for ${video.ID}`)
          const sub = await invoke<SubtitleResult>('prepare_subtitle', {
            videoId: video.ID,
            url,
            sourceLang: config.sourceSubtitleLang,
            targetLang: config.targetSubtitleLang,
          })
          if (sub.ok && sub.srt) {
            srt = sub.srt
            await log(`Subtitle prepared: ${srt}`)
          } else {
            await log('Subtitle preparation failed or no subtitle')
          }
        } catch (e) {
          const err = `${t('noSubtitleAvailable')} ${String(e)}`
          setNotice(err)
          await log(`Subtitle error: ${err}`)
        } finally {
          setSubLoading(false)
          // 字幕準備完後，嘗試掛載；無論 mpv 是否已初始化，都啟動重試機制
          if (srt && !subsAttached.current) {
            void attachAudioAndSubs(srt)
          }
          startSubRetry()
        }
      })()

      setView('player')

      // Get stream info from Rust (proper DASH/Combined selection + user-agent)
      let streamInfo: StreamResult | null = null
      try {
        await log('Resolving stream URL...')
        streamInfo = await invoke<StreamResult>('get_stream_url', { input: {
          videoId: video.ID,
          resolution: config.maxResolution,
          subtitleLang: config.targetSubtitleLang === 'auto_detect' ? undefined : config.targetSubtitleLang,
          playerType: 'internal',
        }})
        setStreamResult(streamInfo)
        streamResultRef.current = streamInfo
        await log(`Stream resolved: ${streamInfo?.path} audio=${!!streamInfo?.audio_url} ua=${!!streamInfo?.user_agent}`)
      } catch (e) {
        await log(`Stream resolution failed: ${String(e)}, falling back to YouTube URL`)
        streamInfo = { path: url, audio_url: null, user_agent: null, subtitles: [] }
        setStreamResult(streamInfo)
        streamResultRef.current = streamInfo
      }

      const videoUrl = streamInfo?.path ?? url
      const audioUrl = streamInfo?.audio_url ?? null
      const userAgent = streamInfo?.user_agent ?? 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36'

      // Start subtitle async immediately after view switch
      void subPromise

      // 屬性觀察清單：必須在 initMpv 之前宣告，並一起傳入 —
      // NoadYT-Desktop 的做法是直接塞進 initialOptions，
      // tauri-plugin-libmpv 的 observeProperties 也會讀同一份陣列做註冊。
      const OBSERVED_PROPERTIES = [
        ['pause', 'flag'],
        ['time-pos', 'double', 'none'],
        ['duration', 'double', 'none'],
      ] as const

      // Initialize mpv with proper options (matching NoadYT-Desktop / smoke test)
      await log('Initializing mpv...')
      const initialOptions: Record<string, string | boolean | number> = {
        hwdec: 'auto-safe',
        'keep-open': 'yes',
        'force-window': 'yes',
        'user-agent': userAgent,
        referrer: 'https://www.youtube.com',
      }
      const mpvConfig = {
        initialOptions,
        observedProperties: OBSERVED_PROPERTIES,
      }
      await initMpv(mpvConfig)
      mpvInitialized.current = true
      // 初始化完成後立即套用字幕樣式（參考 NoadYT-Desktop），不需等待 file-loaded
      void applySubStyle()
      await log('Setting video margin ratio...')
      await setVideoMarginRatio({ bottom: 0.08 })
      // 延遲 200ms 後重設邊距，確保容器尺寸已計算完畢
      setTimeout(() => { void _applyMargins() }, 200)

      await observeProperties(OBSERVED_PROPERTIES, ({ name, data }: { name: string; data: unknown }) => {
        if (name === 'time-pos') {
          const t = typeof data === 'number' ? data : 0
          if (Date.now() - lastSeekRef.current < 1500) return
          _setTimePos(t)
          if (t > 0 && !videoSeenRef.current) markVideoReady()
        } else if (name === 'duration') {
          _setDuration(typeof data === 'number' ? data : 0)
        }
      })

      // Preload audio if available (audio-files property)
      if (audioUrl) {
        await log('Preloading audio via audio-files...')
        try {
          await setProperty('audio-files', JSON.stringify([audioUrl]))
          audioAttached.current = true
        } catch (e) {
          await log(`audio-files failed: ${String(e)}`)
        }
      }

      // Fallback watchdog: 30s
      const startFallbackWatchdog = () => {
        if (fallbackTimer.current !== null) return
        fallbackTimer.current = window.setTimeout(() => {
          if (!videoSeenRef.current) void launchExternal()
        }, 30000)
      }
      startFallbackWatchdog()

      // Video/audio polling
      const startVideoPolling = () => {
        if (videoCheckTimer.current !== null) return
        const tick = async () => {
          if (videoSeen) return
          try {
            const vf = await getProperty('video-format', 'string')
            const fmt = vf == null ? '' : Array.isArray(vf) ? vf.join('|') : String(vf)
            if (fmt && fmt !== 'null') {
              markVideoReady()
              return
            }
            const tp = await getProperty('time-pos', 'double')
            const t = typeof tp === 'number' ? tp : 0
            if (t > 0) {
              setVideoReady(true)
              markVideoReady()
              return
            }
          } catch {}
          videoCheckTimer.current = window.setTimeout(tick, 2000)
        }
        void tick()
      }
      startVideoPolling()

      const markVideoReady = () => {
        videoSeenRef.current = true
        setVideoSeen(true)
        _setVideoReady(true)
        void fetchMediaInfo()
        if (fallbackTimer.current !== null) {
          window.clearTimeout(fallbackTimer.current)
          fallbackTimer.current = null
        }
        if (videoCheckTimer.current !== null) {
          window.clearTimeout(videoCheckTimer.current)
          videoCheckTimer.current = null
        }
      }

      // Listen for events
      unlistenRef.current = await listenEvents(async (event) => {
        if (event.event === 'video-reconfig') {
          markVideoReady()
          // 影片畫面出現後，立即嘗試附掛字幕（不管 srt 是否已經準備好）
          if (!subsAttached.current) void attachAudioAndSubs(srt)
        } else if (event.event === 'audio-reconfig') {
          await log('Audio reconfig detected')
        } else if (event.event === 'file-loaded' && !fileLoadedDone.current) {
          fileLoadedDone.current = true
          await attachAudioAndSubs(srt)
          // 字幕軌道載入後立即套用樣式，確保大小/顏色生效
          void applySubStyle()
          // 立即再試一次，確保 srt 已就緒
          if (srt && !subsAttached.current) void attachAudioAndSubs(srt)
        } else if (event.event === 'end-file') {
          if (event.reason === 'eof') {
            void stopPlayback()
          } else if (event.reason === 'error') {
            if (!videoSeen) {
              void launchExternal()
            } else {
              setNotice('串流中斷，嘗試重新播放中...')
            }
          }
        }
      })

      // Load the video
      await log(`Loading file: ${videoUrl}`)
      await command('loadfile', [videoUrl, 'replace'])
      await log('loadfile command sent')

      // Reset state for new video
      hasTriggeredNext.current = false
      prevEof.current = false
_setVideoEnded(false)
      audioAttached.current = false
      subsAttached.current = false
      fileLoadedDone.current = false
      videoSeenRef.current = false
      setVideoSeen(false)
      _setVideoReady(false)
    } catch (e) {
      const err = `${t('playerFailed')}: ${String(e)}`
      setNotice(err)
      await log(`Player error: ${err}`)
      await stopPlayback()
    } finally {
      stopPrep()
    }
  }

  async function clearCache() {
    try {
      const count = await invoke<number>('clear_subtitle_cache_command')
      setNotice(`${t('cacheCleared')} (${count})`)
    } catch (e) {
      setNotice(String(e))
    }
  }

  return (
    <div className={view === 'player' ? 'app player-mode' : 'app'} style={{ fontFamily: fontStack }}>
      <header className="header">
        <div className="brand">
          <span className="brand-mark">▶</span>
          <h1>{t('appTitle')}</h1>
        </div>
        <div className="header-actions">
          <div className="nav">
            <button className={view === 'main' ? 'active' : ''} onClick={() => setView('main')}>
              {t('home')}
            </button>
          </div>
          <button className="gear" title={t('settings')} onClick={openSettings}>⚙</button>
        </div>
      </header>

      {view === 'main' && (
        <>
          <section className="search-area">
            <div className="search-row">
              <div className="search-box" ref={searchBoxRef}>
                <input
                  value={keyword}
                  placeholder={t('searchPlaceholder')}
                  onChange={(e) => setKeyword(e.currentTarget.value)}
                  onFocus={() => setShowHistory(true)}
                  onKeyDown={(e) => e.key === 'Enter' && recordKeyword()}
                />
                {showHistory && history.length > 0 && (
                  <div className="history">
                    <button className="clear-all" onClick={clearAll}>{t('clearAll')}</button>
                    {history.map((item) => (
                      <div className="history-item" key={item}>
                        <button className="history-keyword" onClick={() => { setKeyword(item); setShowHistory(false) }}>
                          {item}
                        </button>
                        <button className="remove" onClick={() => removeOne(item)}>×</button>
                      </div>
                    ))}
                  </div>
                )}
              </div>
              <button className="primary" onClick={recordKeyword}>{t('search')}</button>
            </div>
            {(preparing || notice) && (
              <p className="notice">
                {preparing ? `${t('preparing')} ${prepSeconds}s` : notice}
              </p>
            )}
          </section>

          {searching && <p className="notice">{t('loading')}</p>}
          {results && results.videos.length > 0 && (
            <section className="results">
              <p className="result-meta">
                {results.keyword} — {results.total_results} / {results.elapsed_seconds}s
              </p>
              <div className="grid">
                {results.videos.map((video) => (
                  <button
                    className="card"
                    key={video.ID}
                    onClick={() => void playVideo(video)}
                  >
                    <div className="thumb-wrap">
                      {video.縮圖 ? (
                        <img src={video.縮圖} alt={video.標題} loading="lazy" />
                      ) : (
                        <div className="no-thumb" />
                      )}
                      <span className="duration">{video.時長}</span>
                    </div>
                    <strong className="card-title">{video.標題 || t('title')}</strong>
                    <span className="card-channel">{video.頻道}</span>
                  </button>
                ))}
              </div>
            </section>
          )}
        </>
      )}

      {view === 'settings' && draft && (
        <section className="settings-page">
          <h2>{t('settings')}</h2>

          <div className="setting-block">
            <div className="setting-head">
              <h3>{t('environment')}</h3>
              <button className="icon-btn" title={t('recheck')} onClick={recheck}>⟳</button>
            </div>
            {envReport ? (
              <>
                <p className="env-line">{t('systemInfo')}: {envReport.cpu} → {envReport.recommended}</p>
                <p className="env-line">
                  {t('requiredPackages')}: {envReport.package_count}
                  {envReport.packages.map((p) => (
                    <span className={p.ok ? 'ok' : 'bad'} key={p.name}> {p.ok ? '✓' : '✗'}{p.name}</span>
                  ))}
                </p>
                {[envReport.ytdlp, envReport.libmpv, ...envReport.external_players].map((item) => (
                  <p className="env-line" key={item.name}>
                    <span className={item.ok ? 'ok' : 'bad'}>{item.ok ? '✓' : '✗'}</span>{' '}
                    {item.name}: {item.detail}
                  </p>
                ))}
              </>
            ) : (
              <p className="hint">
                {config?.environmentChecked ? `✓ ${t('environmentDone')}` : t('loading')}
              </p>
            )}
          </div>

          <div className="setting-block">
            <label>{t('uiLanguage')}</label>
            <select value={draft.uiLanguage} onChange={(e) => updateDraft('uiLanguage', e.currentTarget.value as UiLanguage)}>
              {UI_LANGUAGES.map((item) => (
                <option key={item.code} value={item.code}>{item.label}</option>
              ))}
            </select>
          </div>

          <div className="setting-block">
            <label>{t('fontFamily')}</label>
            <div className="font-dropdown" ref={fontDropdownRef} style={{ position: 'relative', display: 'inline-block', width: '100%' }} onClick={(e) => e.stopPropagation()}>
              <button
                className="font-select"
                type="button"
                style={{
                  width: '100%', textAlign: 'left', padding: '8px 12px', borderRadius: 6,
                  border: '1px solid #334155', background: '#0f172a', color: '#e2e8f0',
                  fontSize: 14, fontFamily: 'var(--app-font)', cursor: 'pointer',
                }}
                onClick={() => setFontDropdownOpen((o) => !o)}
              >
                {activeFont}
              </button>
              {fontDropdownOpen && (
                <div
                  className="font-list"
                  style={{
                    position: 'absolute', zIndex: 9999, top: 'calc(100% + 6px)', left: 0, right: 0,
                    maxHeight: 300, overflowY: 'scroll', background: '#0f172a', color: '#e2e8f0',
                    border: '1px solid #334155', borderTop: 'none',
                    borderBottomLeftRadius: 6, borderBottomRightRadius: 6,
                    boxShadow: '0 10px 30px rgba(0,0,0,0.5)',
                  }}
                  onScroll={(e) => e.stopPropagation()}
                >
                  <div
                    className="font-option"
                    style={{
                      padding: '8px 12px', fontSize: 14, color: activeFont === 'system' ? '#fff' : '#cbd5e1',
                      cursor: 'pointer', whiteSpace: 'nowrap',
                      background: activeFont === 'system' ? '#1d4ed8' : 'transparent',
                      fontWeight: activeFont === 'system' ? 600 : 400,
                    }}
                    onClick={() => { updateDraft('fontFamily', 'system'); setFontDropdownOpen(false) }}
                  >
                    {t('fontSystem')}
                  </div>
                  {fonts.map((name) => {
                    const selected = activeFont === name;
                    return (
                      <div
                        key={name}
                        className="font-option"
                        style={{
                          fontFamily: `'${name.replace(/'/g, "\\'")}'`,
                          padding: '8px 12px', fontSize: 14, color: selected ? '#fff' : '#cbd5e1',
                          cursor: 'pointer', whiteSpace: 'nowrap',
                          background: selected ? '#1d4ed8' : 'transparent',
                          fontWeight: selected ? 600 : 400,
                        }}
                        onClick={() => { updateDraft('fontFamily', name); setFontDropdownOpen(false) }}
                      >
                        {name}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>

          <div className="setting-block">
            <label>{t('maxResults')}</label>
            <div className="range-row">
              <input type="range" min={20} max={120} value={draft.maxResults}
                onChange={(e) => updateDraft('maxResults', Number(e.currentTarget.value))} />
              <input type="number" min={20} max={120} value={draft.maxResults}
                onChange={(e) => updateDraft('maxResults', Number(e.currentTarget.value))} />
            </div>
          </div>

          <div className="setting-block">
            <label>{t('maxResolution')}</label>
            <select value={draft.maxResolution} onChange={(e) => updateDraft('maxResolution', e.currentTarget.value)}>
              {RESOLUTIONS.map((v) => <option key={v} value={v}>{resolutionLabel(v, t)}</option>)}
            </select>
          </div>

          <div className="setting-block">
            <label>{t('sourceSubtitleLanguage')}</label>
            <select value={draft.sourceSubtitleLang} onChange={(e) => updateDraft('sourceSubtitleLang', e.currentTarget.value)}>
              {SUB_LANGS.map((v) => <option key={v} value={v}>{subtitleLabel(v, t)}</option>)}
            </select>
          </div>

          <div className="setting-block">
            <label>{t('subtitleLanguage')}</label>
            <select value={draft.targetSubtitleLang} onChange={(e) => updateDraft('targetSubtitleLang', e.currentTarget.value)}>
              {SUB_LANGS.map((v) => <option key={v} value={v}>{subtitleLabel(v, t)}</option>)}
            </select>
          </div>

          <div className="setting-block">
            <label>{t('playerMode')}</label>
            <select value={draft.playerMode} onChange={(e) => updateDraft('playerMode', e.currentTarget.value)}>
              {PLAYER_MODES.map((v) => <option key={v} value={v}>{playerLabel(v, t)}</option>)}
            </select>
          </div>

          <div className="setting-block">
            <label>{t('performanceMode')}</label>
            <select value={draft.performanceMode} onChange={(e) => updateDraft('performanceMode', e.currentTarget.value)}>
              {['auto', 'high', 'medium', 'low'].map((v) => (
                <option key={v} value={v}>{performanceLabel(v, t)}</option>
              ))}
            </select>
          </div>

          <div className="setting-block">
            <label>{t('subtitleBackgroundOpacity')}</label>
            <div className="range-row">
              <input type="range" min={0} max={100} value={draft.subtitleBackgroundOpacity}
                onChange={(e) => updateDraft('subtitleBackgroundOpacity', Number(e.currentTarget.value))} />
              <input type="number" min={0} max={100} value={draft.subtitleBackgroundOpacity}
                onChange={(e) => updateDraft('subtitleBackgroundOpacity', Number(e.currentTarget.value))} />
            </div>
          </div>

          <div className="setting-actions">
            <button onClick={clearCache}>{t('clearCache')}</button>
            <button className="primary" onClick={saveAndLeave}>{t('saveAndLeave')}</button>
          </div>
          {notice && <p className="notice">{notice}</p>}
        </section>
      )}

      {view === 'player' && (
        <div className="player-view">
          {/* 頂部工具列：返回 + ℹ️，固定在影片最上方 */}
          <div className="player-top-bar">
            <button onClick={() => void stopPlayback()}>{t('back')}</button>
            <span className="bar-title">{current?.標題 ?? ''}</span>
            <span className="bar-time">{String(Math.floor(_timePos / 3600)).padStart(2,'0')}:{String(Math.floor(_timePos / 60) % 60).padStart(2,'0')}:{String(Math.round(_timePos % 60)).padStart(2,'0')}</span>
            <input
              type="range"
              min={0}
              max={Math.max(_duration, 1)}
              value={Math.min(_timePos, _duration || 0)}
              onKeyDown={(e) => {
                const delta = e.key === 'ArrowLeft' ? -10 : e.key === 'ArrowRight' ? 10 : 0
                if (!delta) return
                e.preventDefault()
                const target = Math.max(0, Math.min(_duration || 0, _timePos + delta))
                void command('seek', [target, 'absolute']).catch(() => {})
                _setTimePos(target)
              }}
              onChange={(e) => {
                const target = parseFloat(e.target.value)
                void command('seek', [target, 'absolute']).catch(() => {})
                _setTimePos(target)
              }}
              className="bar-seek"
            />
            <span className="bar-time">{String(Math.floor((_duration || 0) / 3600)).padStart(2,'0')}:{String(Math.floor((_duration || 0) / 60) % 60).padStart(2,'0')}:{String(Math.round((_duration || 0) % 60)).padStart(2,'0')}</span>
            <button onClick={() => void _togglePause()}>
              {isPaused ? '▶' : '⏸'}
            </button>
            <button onClick={() => void _toggleSub()} className={subOn ? 'active' : ''}>
              {subOn ? '字幕開' : '字幕關'}
            </button>
            {subLoading && <span className="sub-loading">字幕獲取中 {subLoadingSec}s</span>}
            <div className="sub-font-dropdown" style={{ position: 'relative', display: 'inline-block' }} onClick={(e) => e.stopPropagation()}>
              <button
                className="sub-font-select"
                type="button"
                style={{
                  width: 120, padding: '3px 6px', borderRadius: 4,
                  border: 'none', background: 'rgba(255,255,255,0.1)', color: '#e2e8f0',
                  fontSize: 11, cursor: 'pointer', textAlign: 'left',
                }}
                onClick={() => setSubFontDropdownOpen((o) => !o)}
              >
                {subFont}
              </button>
              {subFontDropdownOpen && (
                <div
                  style={{
                    position: 'absolute', zIndex: 9999, top: 'calc(100% + 4px)', left: 0, right: 0,
                    maxHeight: 260, overflowY: 'scroll', background: '#0f172a', color: '#e2e8f0',
                    border: '1px solid #334155',
                    boxShadow: '0 10px 30px rgba(0,0,0,0.5)',
                  }}
                  onScroll={(e) => e.stopPropagation()}
                >
                  <div
                    style={{
                      padding: '6px 10px', fontSize: 12,
                      color: subFont === 'Sans' ? '#fff' : '#cbd5e1',
                      cursor: 'pointer', whiteSpace: 'nowrap',
                      background: subFont === 'Sans' ? '#1d4ed8' : 'transparent',
                      fontWeight: subFont === 'Sans' ? 600 : 400,
                    }}
                    onClick={() => { setSubFont('Sans'); setSubFontDropdownOpen(false) }}
                  >
                    Sans
                  </div>
                  {fonts.map((name) => {
                    const selected = subFont === name;
                    return (
                      <div
                        key={name}
                        style={{
                          fontFamily: `'${name.replace(/'/g, "\\'")}'`,
                          padding: '6px 10px', fontSize: 12, color: selected ? '#fff' : '#cbd5e1',
                          cursor: 'pointer', whiteSpace: 'nowrap',
                          background: selected ? '#1d4ed8' : 'transparent',
                          fontWeight: selected ? 600 : 400,
                        }}
                        onClick={() => { setSubFont(name); setSubFontDropdownOpen(false) }}
                      >
                        {name}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
            <span className="bar-time" title="字幕大小">{subSize}</span>
            <input
              type="number"
              min={12}
              max={80}
              value={subSize}
              onChange={(e) => setSubSize(Math.min(80, Math.max(12, Number(e.target.value) || 44)))}
              onKeyDown={(e) => {
                if (e.key === 'ArrowUp') { e.preventDefault(); setSubSize(s => Math.min(80, s + 1)) }
                if (e.key === 'ArrowDown') { e.preventDefault(); setSubSize(s => Math.max(12, s - 1)) }
              }}
              className="bar-select"
              style={{
                width: 44, padding: 2, fontSize: 11, border: '1px solid #334155',
                background: '#1e293b', color: '#e2e8f0', borderRadius: 4, textAlign: 'center',
              }}
              title="字幕大小"
            />
            <span className="bar-time" title="字幕位置">{subPos}%</span>
            <input type="range" min={0} max={100} value={subPos} onChange={(e) => setSubPos(Number(e.target.value))} className="bar-seek bar-sub-pos" style={{accentColor:'#64748b'}} />
            <span className="bar-time">{subPos}%</span>
            <input type="color" value={subColor} onChange={(e) => setSubColor(e.target.value)} className="bar-select" style={{ padding: 2, border: 'none', background: 'transparent', cursor: 'pointer' }} title="字幕顏色" />
            <span className="bar-time" title="字幕背景透明度">BG</span>
            <input type="range" min={0} max={100} value={subBgOpacity} onChange={(e) => setSubBgOpacity(Number(e.target.value))} className="bar-seek bar-sub-bg" style={{accentColor:'#fcd34d'}} />
            <span className="bar-time">{subBgOpacity}%</span>
            <input type="color" value={subBgColor} onChange={(e) => setSubBgColor(e.target.value)} className="bar-select" style={{ padding: 2, border: 'none', background: 'transparent', cursor: 'pointer' }} title="字幕背景顏色" />
            <input
              type="range"
              min={-100}
              max={100}
              value={Math.round(audioDelay / 100)}
              onKeyDown={(e) => {
                const delta = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0
                if (!delta) return
                e.preventDefault()
                const ms = Math.max(-1000, Math.min(1000, audioDelay + delta * 100))
                setAudioDelay(ms)
                void command('set', ['audio-delay', ms / 1000]).catch(() => {})
              }}
              onChange={(e) => {
                const ms = parseInt(e.target.value, 10) * 100
                setAudioDelay(ms)
                void command('set', ['audio-delay', ms / 1000]).catch(() => {})
              }}
              className="bar-seek"
              style={{ accentColor: '#64748b' }}
            />
            <span className="bar-time">{(audioDelay / 1000 >= 0 ? '+' : '')}{(audioDelay / 1000).toFixed(1)}s</span>
            <button
              className={showMediaInfo ? 'active' : ''}
              onClick={() => setShowMediaInfo(!showMediaInfo)}
              title="媒體資訊"
            >
              ℹ️
            </button>
          </div>
          {/* 媒體資訊浮層 */}
          {showMediaInfo && mediaInfo && (
            <div className="media-info-panel">
              <h4>媒體資訊</h4>
              {mediaInfo.video?.codec && <p>編碼: {mediaInfo.video.codec}</p>}
              {mediaInfo.video?.width && mediaInfo.video?.height && (
                <p>解析度: {mediaInfo.video.width} × {mediaInfo.video.height}</p>
              )}
              {mediaInfo.video?.fps && <p>幀率: {mediaInfo.video.fps.toFixed(2)} fps</p>}
              {mediaInfo.audio?.codec && <p>音訊編碼: {mediaInfo.audio.codec}</p>}
              {mediaInfo.duration && <p>長度: {formatDuration(mediaInfo.duration)}</p>}
            </div>
          )}
          {(preparing || notice) && (
            <p className="notice">
              {preparing ? `${t('preparing')} ${prepSeconds}s` : notice}
            </p>
          )}
          {/* MPV 影片區域 */}
          <div className="mpv-video-area">
            <div ref={_videoRef} className="mpv-video-container" />
          </div>
        </div>
      )}

    </div>
  )
}
