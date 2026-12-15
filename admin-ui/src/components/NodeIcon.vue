<script setup lang="ts">
import { computed, defineComponent, type PropType } from 'vue'

import type { IconGlyph } from '@/gen/wormation/v1/flow_pb'
import { renderGlyph, validGlyph } from '@/lib/glyph'
import { nodeIcon } from '@/lib/icons'

// `glyph` is an icon shipped by a plugin package; it takes precedence over
// the built-in icon `name`.
const props = defineProps<{ name?: string; glyph?: IconGlyph }>()

const Glyph = defineComponent({
  props: { glyph: { type: Object as PropType<IconGlyph>, required: true } },
  setup: (p) => () => renderGlyph(p.glyph),
})
const custom = computed(() => validGlyph(props.glyph) ? props.glyph : undefined)
const icon = computed(() => nodeIcon(props.name))
</script>

<template>
  <Glyph
    v-if="custom"
    :glyph="custom"
    aria-hidden="true"
  />
  <component
    :is="icon"
    v-else
    aria-hidden="true"
  />
</template>
