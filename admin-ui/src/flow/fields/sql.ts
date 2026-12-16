export type Dialect = 'PostgreSQL' | 'MySQL' | 'MariaDB'
export const sqlDragType = 'application/x-wormation-sql-name'


export function identifier(dialect: Dialect, ...names: string[]) {
  const mark = dialect === 'PostgreSQL' ? '"' : '`'
  return names.map(name => mark + name.replaceAll(mark, mark + mark) + mark).join('.')
}
