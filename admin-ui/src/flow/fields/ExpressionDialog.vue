<script setup lang="ts">
import { computed, inject, ref, useTemplateRef, watch } from 'vue'

import JsonView from '@/components/JsonView.vue'
import { errorMessage, flowClient } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { expressionInputPage } from '../dataMapping'
import { editorEnvironment } from '../environment'
import ExpressionEditor from './ExpressionEditor.vue'

const props = defineProps<{ value?: string; nodeId: string; runId?: string; assistantAvailable?: boolean; templateMode?: boolean }>()
const environment = inject(editorEnvironment, ref(''))
const page = inject(expressionInputPage)
const sample = computed(() => {
  const input = page?.value
  return input?.nodeId === props.nodeId && input.runId === props.runId ? input : undefined
})
const emit = defineEmits<{ apply: [value: string]; close: []; ask: [source: string] }>()
const source = ref(props.templateMode || props.value?.includes('{{') ? props.value ?? '' : `{{ ${props.value ? JSON.stringify(props.value) : '$json'} }}`)
const editor = useTemplateRef('editor')
const result = ref('')
const resultType = ref('')
const range = ref<{ from: number; to: number }>()
const error = ref('')
const hint = ref('')
const pending = ref(true)
const previewRunId = computed(() => !page || sample.value ? props.runId : undefined)
const sampleDescription = computed(() => {
  if (sample.value) return `${sample.value.label}, item ${sample.value.offset + 1}`
  return previewRunId.value ? 'the first input item of the current run' : 'an empty input item'
})

watch([source, previewRunId, sample, () => props.nodeId, environment], ([source, runId, sample, nodeId, environment], _, cleanup) => {
  const request = new AbortController()
  pending.value = true
  error.value = ''
  result.value = ''
  range.value = undefined
  resultType.value = ''
  const delay = setTimeout(async () => {
    try {
      if (props.templateMode && !source.includes('{{')) {
        result.value = JSON.stringify(source)
        resultType.value = 'text'
        return
      }
      const response = await flowClient.previewExpression({
        expression: source, runId, nodeId, environment, diagnostics: true,
        sample: sample && { sourceNodeId: sample.sourceNodeId, sourcePort: sample.sourcePort, offset: sample.offset },
      }, { signal: request.signal })
      if (!request.signal.aborted) {
        if (response.diagnostic) {
          const { start, end, message } = response.diagnostic
          if (start !== undefined && end !== undefined && start < end && end <= source.length) range.value = { from: start, to: end }
          error.value = message
          return
        }
        const value: unknown = JSON.parse(response.resultJson)
        resultType.value = value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value
        result.value = JSON.stringify(value, null, 2)
      }
    } catch (err) {
      if (!request.signal.aborted) error.value = errorMessage(err)
    } finally {
      if (!request.signal.aborted) pending.value = false
    }
  }, 250)
  cleanup(() => {
    clearTimeout(delay)
    request.abort()
  })
}, { immediate: true })
</script>

<template>
  <Dialog
    :open="true"
    @update:open="!$event && emit('close')"
  >
    <DialogContent
      class="max-h-[92dvh] overflow-y-auto sm:max-w-2xl"
      @escape-key-down="editor?.dismiss() && $event.preventDefault()"
    >
      <DialogHeader>
        <DialogTitle>Edit expression</DialogTitle>
        <DialogDescription>
          Preview uses {{ sampleDescription }}. The full input, item index and linked ancestry may differ when the node runs. Use Ctrl+Space for suggestions.
        </DialogDescription>
      </DialogHeader>
      <ExpressionEditor
        ref="editor"
        v-model="source"
        label="Expression"
        :raw="!templateMode && !source.includes('{{')"
        :range="range"
        expanded
        @catalog-error="hint = $event"
      />
      <Button
        type="button"
        class="justify-self-start"
        variant="ghost"
        size="sm"
        @click="editor?.insertPlaceholder()"
      >
        Insert placeholder
      </Button>
      <div class="space-y-1">
        <h3 class="text-sm font-medium">
          Preview{{ resultType ? ` · ${resultType}` : '' }}
        </h3>
        <p
          v-if="hint"
          class="text-xs text-muted-foreground"
        >
          {{ hint }}
        </p>
        <p
          v-if="pending || error"
          role="status"
          class="text-sm"
          :class="error ? 'text-destructive' : 'text-muted-foreground'"
        >
          {{ error || 'Evaluating…' }}
          <Button
            v-if="range"
            type="button"
            size="sm"
            variant="link"
            @click="editor?.jump()"
          >
            Go to error
          </Button>
        </p>
        <JsonView
          v-else
          class="max-h-48 overflow-auto rounded-md border bg-muted p-2 text-sm"
          :text="result"
        />
        <p
          v-if="!previewRunId && source.includes('$json')"
          class="text-xs text-muted-foreground"
        >
          No sample is selected. Missing fields evaluate to null.
        </p>
      </div>
      <DialogFooter>
        <Button
          v-if="assistantAvailable"
          variant="outline"
          @click="emit('ask', source)"
        >
          Ask AI
        </Button>
        <Button
          variant="ghost"
          @click="emit('close')"
        >
          Cancel
        </Button>
        <Button
          :disabled="!templateMode && !source.trim()"
          @click="emit('apply', templateMode || source.includes('{{') ? source : `{{ ${source} }}`)"
        >
          Apply expression
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
