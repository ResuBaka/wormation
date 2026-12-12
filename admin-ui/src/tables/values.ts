import { Check, Dot, X } from '@lucide/vue'

import { InternalCheckboxGlyph, InternalColumnKind as Kind, InternalFilterOperator as Op, type InternalColumnSpec } from '@/gen/wormation/v1/table_pb'

export { Kind, Op }

export const kindLabels: Record<Kind, string> = {
  [Kind.UNSPECIFIED]: 'Unknown',
  [Kind.VARCHAR]: 'Short text',
  [Kind.TEXT]: 'Long text',
  [Kind.INT]: 'Whole number',
  [Kind.BIGINT]: 'Large whole number',
  [Kind.FLOAT]: 'Decimal number',
  [Kind.BOOLEAN]: 'Yes / No',
  [Kind.JSON]: 'JSON',
  [Kind.DATE]: 'Date',
  [Kind.DATETIME]: 'Date and time',
  [Kind.TIMESTAMP]: 'Date and time with time zone',
  [Kind.TIME]: 'Time',
  [Kind.MONEY]: 'Money',
  [Kind.LINK]: 'Link to table',
  [Kind.RATING]: 'Rating',
  [Kind.COLOR]: 'Color',
  [Kind.SINGLE_SELECT]: 'Single select',
}

const ordered = new Set([Kind.INT, Kind.BIGINT, Kind.FLOAT, Kind.DATE, Kind.DATETIME, Kind.TIMESTAMP, Kind.TIME, Kind.MONEY, Kind.RATING])

export function normalizeColor(value: string) {
  return /^#?[0-9a-f]{6}$/i.test(value) ? `#${value.replace(/^#/, '').toUpperCase()}` : undefined
}

export function checkboxIcon(glyph: InternalCheckboxGlyph) {
  if (glyph === InternalCheckboxGlyph.X) return X
  if (glyph === InternalCheckboxGlyph.DOT) return Dot
  return Check
}

export function selectOptions(spec: InternalColumnSpec) {
  const settings = spec.settings?.presentation
  return settings?.case === 'singleSelect' ? settings.value.options : []
}

export function columnKindLabel(spec?: InternalColumnSpec) {
  return spec?.settings?.presentation.case === 'checkbox' ? 'Checkbox' : kindLabels[spec?.kind ?? Kind.UNSPECIFIED]
}

export function isText(kind: Kind | undefined) {
  return kind === Kind.TEXT || kind === Kind.VARCHAR
}

export function isNumeric(kind: Kind | undefined) {
  return kind === Kind.INT || kind === Kind.BIGINT || kind === Kind.FLOAT || kind === Kind.MONEY
}

export function tableFilterOptions(kind: Kind) {
  const temporal = [Kind.DATE, Kind.DATETIME, Kind.TIMESTAMP, Kind.TIME].includes(kind)
  const options = [
    { value: String(Op.EMPTY), label: 'Is empty' },
    { value: String(Op.NOT_EMPTY), label: 'Is not empty' },
  ]
  if (kind === Kind.BOOLEAN) {
    options.push(
      { value: String(Op.IS_TRUE), label: 'Is true' },
      { value: String(Op.IS_FALSE), label: 'Is false' },
      { value: String(Op.EQUAL), label: 'Equals' },
    )
  } else {
    options.push({ value: String(Op.EQUAL), label: kind === Kind.DATE ? 'On' : 'Equals' })
  }
  if (isText(kind)) {
    options.push(
      { value: String(Op.CONTAINS), label: 'Contains' },
      { value: String(Op.STARTS_WITH), label: 'Starts with' },
      { value: String(Op.ENDS_WITH), label: 'Ends with' },
    )
  }
  if (ordered.has(kind)) {
    options.push(
      { value: String(Op.LESS), label: temporal ? 'Before' : 'Less than' },
      { value: String(Op.GREATER), label: temporal ? 'After' : 'Greater than' },
      { value: String(Op.RANGE), label: 'Inclusive range' },
    )
  }
  return options
}

export function filterTakesValue(operator: number) {
  return [Op.EQUAL, Op.CONTAINS, Op.LESS, Op.GREATER, Op.RANGE, Op.STARTS_WITH, Op.ENDS_WITH].includes(operator)
}

export function controlValue(encoded: string | undefined, kind: Kind): string {
  if (encoded === undefined) return ''
  if (kind === Kind.JSON) return encoded
  const value: unknown = JSON.parse(encoded)
  return typeof value === 'string' || typeof value === 'boolean' || typeof value === 'number' ? String(value) : encoded
}

export function encodeValue(value: string, kind: Kind): string {
  if (kind === Kind.JSON) {
    // Validate syntax while preserving the original numeric lexemes.
    JSON.parse(value)
    return value
  }
  if (kind === Kind.INT || kind === Kind.FLOAT || kind === Kind.RATING) {
    const number = Number(value)
    if (kind === Kind.RATING && (!Number.isInteger(number) || number < 1 || number > 10)) {
      throw new Error('Enter a whole rating from 1 to 10.')
    }
    if (!value.trim() || !Number.isFinite(number) || (kind === Kind.INT && !Number.isInteger(number))) {
      throw new Error(kind === Kind.FLOAT ? 'Enter a finite number.' : 'Enter a whole number.')
    }
    return JSON.stringify(number)
  }
  if (kind === Kind.COLOR) {
    const color = normalizeColor(value)
    if (!color) throw new Error('Enter a six-digit hex color (#RRGGBB).')
    return JSON.stringify(color)
  }
  if (kind === Kind.SINGLE_SELECT && !value) throw new Error('Choose a single-select option.')
  if (kind === Kind.BOOLEAN) return value === 'true' ? 'true' : 'false'
  if (kind === Kind.DATETIME && value.length === 16) return JSON.stringify(`${value}:00`)
  return JSON.stringify(value)
}
