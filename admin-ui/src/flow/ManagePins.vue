<script setup lang="ts">
import { computed, inject, onUnmounted, ref, watch } from 'vue'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Button } from '@/components/ui/button'
import { parseItems, pinActions, pinBytes, readPins, validatePins, type Pins } from './pins'

const props = defineProps<{ nodeId: string; ports: string[]; pins?: string; runId?: string }>()
const emit = defineEmits<{ apply: [pins: Pins]; close: [] }>()
const actions = inject(pinActions)
const model = computed(() => readPins(props.pins))
const port = ref(props.ports[0] ?? 'main')
const text = ref('')
const error = ref('')
const busy = ref(false)
let generation = 0
onUnmounted(() => { generation++ })
watch([port, model], () => {
  generation++
  text.value = JSON.stringify(model.value[port.value] ?? [], null, 2)
  error.value = ''
}, { immediate: true })

function apply(action: 'save' | 'remove' | 'clear') {
  try {
    const next = { ...model.value }
    if (action === 'save') next[port.value] = parseItems(text.value)
    if (action === 'remove') delete next[port.value]
    const pins = action === 'clear' ? {} : next
    validatePins(pins, props.ports)
    emit('apply', pins)
    emit('close')
  } catch (e) {
    error.value = e instanceof Error ? e.message : 'Invalid sample'
  }
}

async function replace() {
  if (!props.runId || !actions || busy.value) return
  const current = generation
  busy.value = true
  try {
    await actions.capture(props.nodeId, props.runId, port.value, () => current === generation)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <Dialog
    open
    @update:open="emit('close')"
  >
    <DialogContent class="max-h-[90vh] overflow-auto">
      <DialogHeader>
        <DialogTitle>Manage pins · {{ nodeId }}</DialogTitle>
        <DialogDescription>
          Saving the flow stores these samples for manual runs only. A pin replaces the whole node.
          Omitted ports and empty arrays both return no items.
        </DialogDescription>
      </DialogHeader>
      <p class="text-sm">
        {{ pins ? pinBytes(model) : 0 }} / 1,048,576 bytes pinned
      </p>
      <div class="flex flex-wrap gap-2">
        <Button
          v-for="name in ports"
          :key="name"
          :variant="port === name ? 'default' : 'outline'"
          :disabled="busy"
          @click="port = name"
        >
          {{ name }} · {{ model[name] ? `${model[name].length} items` : 'omitted' }}
        </Button>
      </div>
      <label class="grid gap-2 text-sm">Pinned output · JSON array of objects
        <textarea
          v-model="text"
          rows="9"
          class="rounded-md border bg-background p-3 font-mono text-xs"
          :disabled="busy"
          spellcheck="false"
        />
      </label>
      <p
        v-if="error"
        role="alert"
        class="text-sm text-destructive"
      >
        {{ error }}
      </p>
      <div class="flex flex-wrap gap-2">
        <Button
          :disabled="busy"
          @click="apply('save')"
        >
          Save pin
        </Button>
        <Button
          v-if="runId"
          variant="outline"
          :disabled="busy"
          @click="replace"
        >
          Replace from recorded output
        </Button>
        <Button
          variant="outline"
          :disabled="busy || !model[port]"
          @click="apply('remove')"
        >
          Remove port
        </Button>
        <Button
          variant="ghost"
          :disabled="busy || !pins"
          @click="apply('clear')"
        >
          Clear all pins
        </Button>
      </div>
    </DialogContent>
  </Dialog>
</template>
