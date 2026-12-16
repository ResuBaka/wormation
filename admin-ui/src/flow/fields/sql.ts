export type Dialect = 'PostgreSQL' | 'MySQL' | 'MariaDB'

export function identifier(dialect: Dialect, ...names: string[]) {
  const mark = dialect === 'PostgreSQL' ? '"' : '`'
  return names.map(name => mark + name.replaceAll(mark, mark + mark) + mark).join('.')
}
