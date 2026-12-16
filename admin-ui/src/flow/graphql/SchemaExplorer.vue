<script setup lang="ts">
import { computed, ref } from 'vue'
import { getNamedType, isEnumType, isInputObjectType, isInterfaceType, isObjectType, isUnionType,
  type GraphQLField, type GraphQLSchema } from 'graphql'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'

const props = defineProps<{ schema: GraphQLSchema }>()
const emit = defineEmits<{ insert: [parent: string, field: GraphQLField<unknown, unknown>] }>()
const path = ref<string[]>([])
const search = ref('')
const type = computed(() => props.schema.getType(path.value.at(-1) ?? ''))
const roots = computed(() => [props.schema.getQueryType(), props.schema.getMutationType(), props.schema.getSubscriptionType()])
const matches = (name: string) => name.toLowerCase().includes(search.value.trim().toLowerCase())
const types = computed(() => Object.values(props.schema.getTypeMap()).filter(t => !t.name.startsWith('__') &&
  (matches(t.name) || ((isObjectType(t) || isInterfaceType(t)) && Object.keys(t.getFields()).some(matches))))
  .sort((a, b) => a.name.localeCompare(b.name)))
function browse(name?: string) {
  search.value = ''
  if (name) path.value.push(name)
  else path.value = []
}
</script>

<template>
  <nav
    class="space-y-3 break-words p-3 text-sm"
    aria-label="Schema explorer"
  >
    <div class="flex items-center justify-between">
      <strong>Schema explorer</strong>
      <Button
        v-if="type"
        size="sm"
        variant="ghost"
        @click="path.pop(); search = ''"
      >
        ← Back
      </Button>
    </div>
    <div class="flex flex-wrap gap-2">
      <button
        class="link"
        @click="browse()"
      >
        All types
      </button>
      <template
        v-for="root in roots"
        :key="root?.name"
      >
        <button
          v-if="root"
          class="link"
          @click="browse(root.name)"
        >
          {{ root.name }}
        </button>
      </template>
    </div>
    <Input
      v-model="search"
      :placeholder="type ? 'Filter fields' : 'Find types or fields'"
    />
    <template v-if="!type">
      <button
        v-for="entry in types"
        :key="entry.name"
        class="block font-mono hover:underline"
        @click="browse(entry.name)"
      >
        {{ entry.name }}
      </button>
    </template>
    <template v-else>
      <h3 class="font-mono font-semibold">
        {{ type.name }}
      </h3>
      <p class="text-muted-foreground">
        {{ type.description }}
      </p>
      <template v-if="isInterfaceType(type) || isObjectType(type)">
        <button
          v-for="iface in type.getInterfaces()"
          :key="iface.name"
          class="link"
          @click="browse(iface.name)"
        >
          Implements {{ iface.name }}
        </button>
        <template
          v-for="field in type.getFields()"
          :key="field.name"
        >
          <div
            v-if="matches(field.name)"
            class="space-y-1 border-t pt-2"
          >
            <button
              class="font-mono font-bold hover:underline"
              :title="`Insert ${field.name}`"
              @click="emit('insert', type.name, field)"
            >
              + {{ field.name }}
            </button>
            <div
              v-for="arg in field.args"
              :key="arg.name"
              class="pl-3 font-mono text-xs"
            >
              {{ arg.name }}: <button
                class="link"
                @click="browse(getNamedType(arg.type).name)"
              >
                {{ String(arg.type) }}
              </button>
              <span v-if="arg.defaultValue !== undefined"> = {{ JSON.stringify(arg.defaultValue) }}</span>
              <p class="text-muted-foreground">
                {{ arg.description }}
              </p>
            </div>
            <button
              class="link"
              @click="browse(getNamedType(field.type).name)"
            >
              → {{ String(field.type) }}
            </button>
            <p
              v-if="field.deprecationReason != null"
              class="text-destructive"
            >
              Deprecated: {{ field.deprecationReason }}
            </p>
            <p class="text-muted-foreground">
              {{ field.description }}
            </p>
          </div>
        </template>
      </template>
      <template v-if="isInterfaceType(type) || isUnionType(type)">
        <button
          v-for="member in schema.getPossibleTypes(type)"
          :key="member.name"
          class="link block"
          @click="browse(member.name)"
        >
          {{ member.name }}
        </button>
      </template>
      <template v-if="isEnumType(type)">
        <p
          v-for="item in type.getValues().filter(v => matches(v.name))"
          :key="item.name"
        >
          {{ item.name }} {{ item.description }} {{ item.deprecationReason }}
        </p>
      </template>
      <template v-if="isInputObjectType(type)">
        <div
          v-for="input in Object.values(type.getFields()).filter(v => matches(v.name))"
          :key="input.name"
        >
          {{ input.name }}: <button
            class="link"
            @click="browse(getNamedType(input.type).name)"
          >
            {{ String(input.type) }}
          </button>
          <span v-if="input.defaultValue !== undefined"> = {{ JSON.stringify(input.defaultValue) }}</span>
          <p>{{ input.description }}</p>
        </div>
      </template>
    </template>
  </nav>
</template>

<style scoped>
.link { color: var(--json-key); cursor: pointer; font-family: var(--font-mono); }
.link:hover { text-decoration: underline; }
</style>
