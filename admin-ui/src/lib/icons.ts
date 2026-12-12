// Node icons sent by the server (NodeType.icon). Two namespaces:
// - a Lucide icon name in kebab-case, e.g. `globe` (only the names registered below), and
// - `brand:<name>`, a Wormation brand glyph from ./brand-icons (svg/<name>.svg).
// Unknown names fall back to `box`. `node-icons.json` lists the icons of all built-in
// nodes; `icons.test.ts` checks that each of them resolves.
import {
  AlarmClock,
  Archive,
  ArrowDownWideNarrow,
  Binary,
  BookText,
  Bot,
  BotMessageSquare,
  Box,
  Calculator,
  CalendarClock,
  CalendarCog,
  CalendarDays,
  CalendarRange,
  CirclePlay,
  ClipboardCheck,
  Clock,
  CloudUpload,
  Code,
  CodeXml,
  CopyMinus,
  Database,
  DatabaseSearch,
  Diff,
  File,
  FileCode,
  FileDigit,
  FileInput,
  FileJson,
  Files,
  FileOutput,
  FilePenLine,
  FileSpreadsheet,
  FileText,
  Filter,
  Folder,
  FolderLock,
  FolderOpen,
  FolderSearch,
  GitBranch,
  GitFork,
  GitPullRequestArrow,
  Globe,
  Hourglass,
  Inbox,
  Layers,
  List,
  ListEnd,
  ListFilter,
  ListOrdered,
  ListTree,
  LogIn,
  Mail,
  Merge,
  MessageSquare,
  MessageSquareReply,
  MessageSquareText,
  MoveRight,
  Newspaper,
  Package,
  Paintbrush,
  Pencil,
  PencilLine,
  Radio,
  Reply,
  Rss,
  ScanText,
  ScrollText,
  Send,
  ShieldCheck,
  Shuffle,
  Signpost,
  Sparkles,
  Split,
  SquareTerminal,
  ServerCog,
  StickyNote,
  Table2,
  Tags,
  TriangleAlert,
  Ungroup,
  Webhook,
  Workflow,
} from '@lucide/vue'
import type { Component } from 'vue'

import { BRAND_ICONS } from './brand-icons'

export const BRAND_PREFIX = 'brand:'

export const NODE_ICONS: Record<string, Component> = {
  // Triggers
  'circle-play': CirclePlay,
  webhook: Webhook,
  'alarm-clock': AlarmClock,
  'triangle-alert': TriangleAlert,
  'log-in': LogIn,
  'git-pull-request-arrow': GitPullRequestArrow,
  'git-branch': GitBranch,
  rss: Rss,
  'folder-search': FolderSearch,
  inbox: Inbox,
  // AI
  bot: Bot,
  'bot-message-square': BotMessageSquare,
  'message-square-text': MessageSquareText,
  tags: Tags,
  'scan-text': ScanText,
  'shield-check': ShieldCheck,
  binary: Binary,
  'database-search': DatabaseSearch,
  files: Files,
  // Flow
  split: Split,
  signpost: Signpost,
  filter: Filter,
  merge: Merge,
  hourglass: Hourglass,
  'clipboard-check': ClipboardCheck,
  workflow: Workflow,
  package: Package,
  // Data
  calculator: Calculator,
  'pencil-line': PencilLine,
  layers: Layers,
  diff: Diff,
  'arrow-down-wide-narrow': ArrowDownWideNarrow,
  'list-end': ListEnd,
  'copy-minus': CopyMinus,
  ungroup: Ungroup,
  'calendar-cog': CalendarCog,
  'calendar-days': CalendarDays,
  'calendar-range': CalendarRange,
  'file-json': FileJson,
  'list-tree': ListTree,
  'code-xml': CodeXml,
  'file-code': FileCode,
  'file-digit': FileDigit,
  'file-input': FileInput,
  'file-output': FileOutput,
  'file-pen-line': FilePenLine,
  'file-spreadsheet': FileSpreadsheet,
  'table-2': Table2,
  'file-text': FileText,
  shuffle: Shuffle,
  paintbrush: Paintbrush,
  // Network, integrations, utility
  'cloud-upload': CloudUpload,
  globe: Globe,
  reply: Reply,
  send: Send,
  'folder-lock': FolderLock,
  'square-terminal': SquareTerminal,
  'server-cog': ServerCog,
  'scroll-text': ScrollText,
  'move-right': MoveRight,
  'sticky-note': StickyNote,
  code: Code,
  // Generic names that plugins and older descriptors use.
  archive: Archive,
  'book-text': BookText,
  newspaper: Newspaper,
  'calendar-clock': CalendarClock,
  clock: Clock,
  database: Database,
  file: File,
  folder: Folder,
  'folder-open': FolderOpen,
  'git-fork': GitFork,
  list: List,
  'list-filter': ListFilter,
  'list-ordered': ListOrdered,
  mail: Mail,
  'message-square': MessageSquare,
  'message-square-reply': MessageSquareReply,
  pencil: Pencil,
  radio: Radio,
  sparkles: Sparkles,
  box: Box,
}

const warned = new Set<string>()

/** The registered icon for `name`, or undefined. */
export function findNodeIcon(name: string | undefined): Component | undefined {
  if (!name) return undefined
  if (name.startsWith(BRAND_PREFIX)) return BRAND_ICONS[name.slice(BRAND_PREFIX.length)]
  return NODE_ICONS[name]
}

export function nodeIcon(name: string | undefined): Component {
  const icon = findNodeIcon(name)
  if (icon) return icon
  if (name && import.meta.env.DEV && !warned.has(name)) {
    warned.add(name)
    console.warn(`Unknown node icon "${name}"; showing "box". Register it in src/lib/icons.ts.`)
  }
  return Box
}
