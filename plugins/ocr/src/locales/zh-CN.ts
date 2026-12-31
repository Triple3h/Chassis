/** 「文字识别」全部用户可见文案（单一来源）。 */
export const APP = {
  clipboardDenied: '未获得剪贴板读取权限。可选择本地图片，或在插件管理中恢复 clipboard.read。',
  screenshotDenied: '未获得截图权限。可在插件管理中恢复 screenshot。',
  title: '文字识别',
  offlineChip: '纯本地离线',
  windowSubtitle: '截图 / 图片 / 剪贴板图片本地离线识字，可复制、编辑、重新识别',

  loadingStatus: '正在检测系统 OCR 引擎…',
  statusUnavailableTitle: 'OCR 当前不可用',
  statusRedetect: '重新检测',
  fallbackLanguageHint: '系统未安装中文 OCR 语言包，当前可用的识别语言：{langs}。',
  nonHostTitle: '请在 Chassis 启动台中打开',
  nonHostHint: '浏览器预览只能查看界面，无法调用系统 OCR 引擎、本地文件选择和剪贴板能力。',

  toolbar: {
    screenshot: '截图识字',
    screenshotBusy: '等待截图…',
    pick: '选择图片',
    pickBusy: '选择中…',
    clipboard: '读取剪贴板图片',
    clipboardBusy: '读取中…',
    cancelWait: '取消等待',
    languageLabel: '识别语言',
    languageAuto: '自动（推荐）',
    mixed: '智能混合（中英）',
    history: '历史',
    settings: '设置',
  },

  empty: {
    title: '截图、选图或读取剪贴板，离线提取文字',
    hint: '支持 PNG / JPEG / BMP / WebP / GIF，单张不超过 20MB；识别结果可编辑、复制与重新识别。',
    primary: '截图识字',
  },

  pane: {
    previewTitle: '图片预览',
    resultTitle: '识别结果',
    noPreview: '这次识别没有可显示的预览图',
    sourceImage: '{w} × {h} · {size}',
    fromHistory: '来自历史记录',
    retry: '重新识别',
    copyAll: '复制全部',
    clear: '清空',
    recognizedAt: '识别时间 {time}',
    langChip: '识别语言',
    engineChip: '引擎',
    elapsedChip: '耗时',
    confidenceChip: '置信度',
    edited: '已编辑',
    linesSummary: '{chars} 字 · {lines} 行',
  },

  result: {
    compare: '对照原文',
    rawTitle: '主引擎原始识别结果',
    rawHint: '此处保留主引擎输出的空格与标点，关闭后返回编辑内容。',
    placeholder: '识别结果会显示在这里，可直接编辑后复制。',
    truncated: '识别结果较长，已按协议上限截断显示；当前显示的是完整可复制内容。',
    fallback: '未使用中文 OCR 语言包，本次由 {lang} 引擎识别；中文准确率可能下降。',
    historyNoSource: '当前结果没有可重新识别的原图（来自历史记录或临时图已清理）；请重新选择图片或截图。',
    emptyText: '没有识别到文字，可以换一张更清晰的图片重试。',
    busyRecognizing: '正在识别文字…',
  },

  history: {
    title: '识别历史',
    subtitle: '仅保存在本机插件数据目录（明文），不保存图片与路径',
    toggleLabel: '保存识别历史',
    toggleHint: '默认关闭；开启后识别文本与元信息会明文保存在本机，可随时关闭并清空。',
    disabledTitle: '识别历史已关闭',
    disabledHint: '当前只保留本次会话的结果。开启后，历史会明文保存在本机插件数据目录。',
    emptyTitle: '还没有识别历史',
    emptyHint: '开启历史并识别一次后，记录会出现在这里。',
    clear: '清空历史',
    clearArmed: '再次点击确认清空',
    deleteOne: '删除这条记录',
    useEntry: '载入这条文本',
    total: '共 {n} 条',
    savedToast: '已保存到识别历史',
    clearedToast: '已清空识别历史',
    saveFailed: '历史保存失败（识别结果不受影响）',
    deleteFailed: '删除历史记录失败，已保留原记录',
    clearFailed: '清空识别历史失败，已保留原列表',
  },

  settings: {
    title: '设置',
    subtitle: '偏好与本地数据',
    autoClipboard: '打开时自动识别剪贴板图片',
    autoClipboardHint: '每次打开只读取一次，有图就识别。自动识别的结果不写入历史。',
    saveHistory: '保存识别历史',
    saveHistoryHint: '默认关闭。开启后识别文本与元信息（语言、引擎、耗时）会明文保存在本机插件数据目录；不会保存图片和原始路径。',
    privacyTitle: '隐私与本地数据',
    privacyLines: [
      '识别完全在本机完成，不联网、不上传图片或文本。',
      '历史默认关闭；开启后仅保存识别文本与元信息，可在「历史」中关闭并清空。',
      '剪贴板或截图产生的临时图片只写入插件数据目录的 tmp 子目录，并自动清理旧文件。',
    ],
    cleanTemp: '清理临时图片',
    cleanTempHint: '删除由文字识别生成的临时 PNG，不影响识别历史。',
    clearHistory: '清空历史记录',
    close: '关闭',
    cleanedTempToast: '已清理 {n} 张临时图片',
    cleanTempFailedToast: '清理临时图片失败',
    cleanTempPartialToast: '已清理 {removed} 张，{failed} 张删除失败',
    prefsSaveFailed: '设置保存失败，已恢复原配置',
    noHistoryToast: '当前没有可清空的历史',
  },

  footer: {
    screenshot: '截图识字',
    copied: '已复制识别结果',
    copyFailed: '复制失败，请手动选中文本复制',
    copyEmpty: '没有可复制的内容',
    historyCount: '历史 {n}',
    offline: '本地离线识别',
    engineReady: 'OCR 就绪',
    languageAuto: '自动语言',
  },

  actions: {
    retry: '重试',
    redetect: '重新检测',
    pickImage: '改用选择图片',
    readClipboard: '读取剪贴板图片',
    screenshot: '截图识字',
    cancel: '取消',
  },
} as const

export const ENGINE_LABELS: Record<string, string> = {
  vision: 'macOS Vision',
  winrt: 'Windows OCR',
  unsupported: '不支持的平台',
}

export const SOURCE_LABELS: Record<string, string> = {
  file: '本地图片',
  clipboard: '剪贴板',
  screenshot: '截图',
  history: '历史记录',
}

export const LANGUAGE_LABELS: Record<string, string> = {
  'zh-Hans': '简体中文',
  'zh-Hant': '繁體中文',
  en: 'English',
  ja: '日本語',
  ko: '한국어',
  fr: 'Français',
  de: 'Deutsch',
  es: 'Español',
  it: 'Italiano',
  pt: 'Português',
  ru: 'Русский',
}

export interface ErrorCopy {
  title: string
  message: string
  hint: string
}

/** 业务错误码 → 可读标题/说明/下一步。后端返回的 hint 优先于这里。 */
export const ERROR_TEXT: Record<string, ErrorCopy> = {
  BAD_ARGS: {
    title: '请求参数有误',
    message: '这次识别请求缺少必要信息，未能开始。',
    hint: '请重新发起截图、选择图片或读取剪贴板。',
  },
  ENGINE_MISSING: {
    title: 'OCR 引擎不可用',
    message: '没有找到可用的系统 OCR 引擎。',
    hint: '请重新构建或重新安装「文字识别」插件；macOS 需要随插件编译的 ocr-engine，Windows 需要可用的系统 OCR 组件。',
  },
  UNSUPPORTED_PLATFORM: {
    title: '当前平台暂不支持',
    message: '文字识别目前仅支持 macOS 与 Windows。',
    hint: '请在受支持的平台使用本插件。',
  },
  LANGUAGE_MISSING: {
    title: '缺少 OCR 语言包',
    message: '系统没有安装所选语言（或没有任何可用语言）的 OCR 能力。',
    hint: '请改选系统已安装的其它语言；Windows 可在「设置 → 时间和语言 → 语言和区域 → 语言选项 → 可选功能」中安装「光学字符识别 (OCR)」。',
  },
  PERMISSION_DENIED: {
    title: '没有屏幕录制权限',
    message: '系统未允许 Chassis 捕获屏幕内容，无法截图识字。',
    hint: '到「系统设置 → 隐私与安全性 → 屏幕录制」中勾选 Chassis 并重新打开启动台；期间仍可选择图片或读取剪贴板识字。',
  },
  CLIPBOARD_NO_IMAGE: {
    title: '剪贴板里没有图片',
    message: '当前剪贴板内容不是可读取的图片。',
    hint: '请先截图或复制一张图片，再点击「读取剪贴板图片」。',
  },
  CLIPBOARD_UNCHANGED: {
    title: '没有检测到新截图',
    message: '剪贴板没有出现新的图片，可能已取消截图。',
    hint: '可以重新点击「截图识字」，或改用「选择图片 / 读取剪贴板图片」。',
  },
  FILE_NOT_FOUND: {
    title: '找不到所选图片',
    message: '图片可能已被移动、重命名或删除。',
    hint: '请重新选择一张本地图片。',
  },
  FILE_TOO_LARGE: {
    title: '图片超过 20MB 上限',
    message: '所选图片文件过大，无法进行本地识别。',
    hint: '请压缩或裁剪图片后重试。',
  },
  UNSUPPORTED_FORMAT: {
    title: '暂不支持这种图片格式',
    message: '图片文件头不属于受支持的格式。',
    hint: '支持 PNG / JPEG / BMP / WebP / GIF；HEIC、SVG、PDF 等请先转换为常见图片格式。',
  },
  INVALID_IMAGE: {
    title: '图片无法读取',
    message: '图片可能已损坏、尺寸异常或格式不完整。',
    hint: '请换一张图片重试。',
  },
  CANCELLED: {
    title: '截图已取消',
    message: '本次截图已取消，原有识别结果已保留。',
    hint: '可以重新点击「截图识字」，或改用「选择图片 / 读取剪贴板图片」。',
  },
  TIMEOUT: {
    title: '操作超时',
    message: '等待系统或 OCR 引擎响应超时。',
    hint: '请重试；若截图工具没有响应，可改用「选择图片」或「读取剪贴板图片」。',
  },
  OCR_FAILED: {
    title: '文字识别失败',
    message: '系统 OCR 引擎未能完成本次识别。',
    hint: '请重试；仍然失败时可以换一张更清晰、尺寸适中的图片。',
  },
  BITMAP_FAILED: {
    title: '图片转换失败',
    message: '无法把图片转换为系统 OCR 所需的位图格式。',
    hint: '请换一张常见格式的图片重试。',
  },
  TEMP_FAILED: {
    title: '临时文件写入失败',
    message: '无法在插件数据目录保存临时图片。',
    hint: '请检查插件数据目录是否可写后重试。',
  },
  HOST_ERROR: {
    title: '无法连接启动台服务',
    message: '调用本地 OCR 脚本时没有收到启动台的响应。',
    hint: '请确认启动台仍在运行，然后重试。',
  },
  CAPABILITY_DENIED: {
    title: '缺少所需权限',
    message: '启动台没有授予文字识别所需的插件能力。',
    hint: '请在「设置 → 插件管理 → 文字识别」中允许所需能力后重试。',
  },
  SCREENSHOT_FAILED: {
    title: '系统截图工具不可用',
    message: '没有成功唤起系统区域截图。',
    hint: 'Windows 请确认「截图工具」可用；也可以改用「选择图片」或「读取剪贴板图片」。',
  },
  SCREENSHOT_BUSY: {
    title: '截图任务进行中',
    message: '已有系统交互或截图任务正在进行，本次截图未启动。',
    hint: '请先完成或取消当前截图 / 文件选择，然后再试一次。',
  },
  DIALOG_FAILED: {
    title: '无法打开文件选择框',
    message: '系统文件选择框未能打开或返回结果。',
    hint: '请重试，或改用剪贴板图片识字。',
  },
  UNKNOWN: {
    title: '操作失败',
    message: '暂时无法完成这次操作。',
    hint: '请稍后重试。',
  },
}
