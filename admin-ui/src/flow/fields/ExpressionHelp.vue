<script setup lang="ts">
import { computed, onMounted, ref, useTemplateRef } from 'vue'
import type { ExpressionFunction } from '@/gen/wormation/v1/flow_pb'
import { Button } from '@/components/ui/button'

const props = defineProps<{ functions: readonly ExpressionFunction[]; symbol: string }>()
const emit = defineEmits<{ insert: [source: string]; close: [] }>()
const search = useTemplateRef('search')
const query = ref(props.symbol)
onMounted(() => search.value?.select())

const local = [
  ['Recipes', '15 minutes ago', '$now.sub(15, "minutes")', 'At 00:05 UTC this returns 23:50 on the previous day.'],
  ['Recipes', 'Start of the Berlin day', '$now.startOf("day", "Europe/Berlin")', 'Use an IANA zone on each operation. A calendar day preserves wall time; 24 hours measures elapsed time.'],
  ['Recipes', 'First day of next month', '$now.startOf("month").add(1, "months")', 'Use the next boundary as an exclusive upper limit. Default zone: UTC.'],
  ['Recipes', 'Older than 30 minutes', 'diff($now, $json.createdAt, "minutes") > 30', 'Subtract the earlier timestamp from the later one. Requires createdAt.'],
  ['Variables', '$json', '$json', 'Current item. Use $json.name to read a field.'],
  ['Variables', '$now', '$now', 'UTC timestamp shared by all placeholders in this render.'],
  ['Variables', '$input', '$input', 'Input items.'],
  ['Variables', '$itemIndex', '$itemIndex', 'Zero-based item index.'],
  ['Variables', '$run', '$run.input', 'Workflow input. Use $run.id for the run ID.'],
  ['Variables', '$vars', '$vars', 'Environment variables.'],
  ['Variables', '$value and $index', 'mapBy([2, 4], $value + $index)', 'Current element and index in a collection expression. Returns [2, 5].'],
  ['Operators', 'Null fallback ??', '$json.name ?? "Guest"', 'Evaluate the fallback only for null.'],
  ['Operators', 'Arithmetic + - * / %', '2 + 3 * 4', 'Returns 14. Use + on strings to concatenate.'],
  ['Operators', 'Comparison and logic', '1 < 2 && 2 != 3', 'Compare with == != < <= > >= and combine with && || !.'],
] as const
const entries = computed(() => [
  ...local.map(([group, title, example, description]) => ({ group, title, example, description, result: '' })),
  ...props.functions.filter((f) => !['plus', 'minus'].includes(f.name)).map((f) => ({
    group: `Functions · ${f.group}`, title: f.signature + (f.resultType ? ` → ${f.resultType}` : ''),
    example: f.example, result: f.exampleResult,
    description: [f.description, f.name === 'sub' ? 'Alias: minus.' : f.name === 'add' ? 'Alias: plus.' : '',
      ...(f.parameters ?? []).flatMap((p) => p.choices.length ? [`${p.label}: ${p.choices.join(', ')}`] : [])].filter(Boolean).join(' '),
  })),
].filter((item) => Object.values(item).join(' ').toLowerCase().includes(query.value.trim().toLowerCase())))
</script>

<template>
  <section
    class="min-w-0 space-y-2 rounded-md border p-2 text-xs"
    aria-label="Expression help"
  >
    <div class="flex items-center gap-2">
      <input
        ref="search"
        v-model="query"
        type="search"
        aria-label="Search expression help"
        placeholder="Search, e.g. 15 minutes ago"
        class="min-w-0 flex-1 rounded border bg-background p-2"
        @keydown.enter.prevent="entries[0]?.example && emit('insert', entries[0].example)"
      >
      <Button
        type="button"
        size="sm"
        variant="ghost"
        @click="emit('close')"
      >
        Close help
      </Button>
    </div>
    <p class="text-muted-foreground">
      A single <code v-pre>{{ expression }}</code> keeps its type. Adding surrounding text produces a string. ? marks optional arguments.
      <a
        href="/help/flows/editor#expression-help"
        target="_blank"
        rel="noopener"
        class="underline"
      >User Guide</a>
    </p>
    <div class="max-h-52 overflow-y-auto">
      <p v-if="!entries.length">
        No matches. Try a function name or “minutes”.
      </p>
      <div
        v-for="(item, index) in entries"
        :key="item.title"
        class="border-t py-2"
      >
        <h4
          v-if="entries[index - 1]?.group !== item.group"
          class="mb-1 font-semibold"
        >
          {{ item.group }}
        </h4>
        <Button
          v-if="item.example"
          type="button"
          variant="outline"
          size="sm"
          class="float-right ml-2"
          :aria-label="`Insert ${item.title}`"
          @click="emit('insert', item.example)"
        >
          Insert
        </Button>
        <strong class="break-words">{{ item.title }}</strong>
        <p class="text-muted-foreground">
          {{ item.description }}
        </p>
        <code class="break-all">{{ item.example }}{{ item.result ? ` → ${item.result}` : '' }}</code>
      </div>
    </div>
  </section>
</template>
