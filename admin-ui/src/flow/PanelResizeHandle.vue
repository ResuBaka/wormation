<script setup lang="ts">
import { computed, shallowRef } from 'vue'

const props = defineProps<{
  side: 'left' | 'right'
  width: number
  minWidth: number
  maxWidth: number
} | {
  side: 'top'
  height: number
  minHeight: number
  maxHeight: number
}>()
const emit = defineEmits<{ resize: [size: number]; reset: [] }>()
const drag = shallowRef<{ pointerId: number; position: number; size: number }>()
const verticalDrag = computed(() => props.side === 'top')
const size = computed(() => props.side === 'top' ? props.height : props.width)
const min = computed(() => props.side === 'top' ? props.minHeight : props.minWidth)
const max = computed(() => props.side === 'top' ? props.maxHeight : props.maxWidth)

function resize(value: number) {
  emit('resize', Math.round(Math.min(max.value, Math.max(min.value, value))))
}

function position(event: PointerEvent) {
  return verticalDrag.value ? event.clientY : event.clientX
}

function startResize(event: PointerEvent) {
  const handle = event.currentTarget
  if (event.button !== 0 || drag.value || !(handle instanceof HTMLElement)) return
  event.preventDefault()
  handle.focus({ preventScroll: true })
  handle.setPointerCapture(event.pointerId)
  drag.value = { pointerId: event.pointerId, position: position(event), size: size.value }
}

function moveResize(event: PointerEvent) {
  const start = drag.value
  if (!start || start.pointerId !== event.pointerId) return
  const delta = position(event) - start.position
  resize(start.size + (props.side === 'right' ? delta : -delta))
}

function stopResize(event: PointerEvent) {
  if (drag.value?.pointerId === event.pointerId) drag.value = undefined
}

function resizeByKey(event: KeyboardEvent) {
  const step = event.shiftKey ? 48 : 16
  const delta = props.side === 'right' ? step : -step
  if (event.key === (verticalDrag.value ? 'ArrowUp' : 'ArrowLeft')) resize(size.value - delta)
  else if (event.key === (verticalDrag.value ? 'ArrowDown' : 'ArrowRight')) resize(size.value + delta)
  else if (event.key === 'Home') resize(min.value)
  else if (event.key === 'End') resize(max.value)
  else return
  event.preventDefault()
}
</script>

<template>
  <div
    class="resize-handle"
    :class="{ resizing: drag }"
    :data-side="side"
    role="separator"
    :aria-orientation="verticalDrag ? 'horizontal' : 'vertical'"
    :aria-valuenow="size"
    :aria-valuemin="min"
    :aria-valuemax="max"
    tabindex="0"
    title="Drag to resize, double-click to reset"
    @pointerdown="startResize"
    @pointermove="moveResize"
    @lostpointercapture="stopResize"
    @dblclick="emit('reset')"
    @keydown="resizeByKey"
  />
</template>

<style scoped>
.resize-handle {
  position: absolute;
  inset-block: 0;
  z-index: 10;
  width: 8px;
  cursor: col-resize;
  touch-action: none;
}
.resize-handle[data-side='left'] {
  left: -4px;
}
.resize-handle[data-side='right'] {
  right: -4px;
}
.resize-handle[data-side='top'] {
  position: relative;
  flex: none;
  width: 100%;
  height: 10px;
  cursor: row-resize;
}
.resize-handle[data-side='top']::after {
  inset: 3px 0;
  margin: auto;
  width: 3rem;
  border-radius: 2px;
  background: var(--muted-foreground);
}
.resize-handle::after {
  position: absolute;
  inset: 0 3px;
  background: transparent;
  content: '';
}
.resize-handle:hover::after,
.resize-handle:focus-visible::after,
.resize-handle.resizing::after {
  background: var(--primary);
}
.resize-handle:focus-visible {
  outline: none;
}
</style>
