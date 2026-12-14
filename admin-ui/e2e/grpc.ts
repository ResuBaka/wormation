import type { Route } from '@playwright/test'
import type { Code } from '@connectrpc/connect'

function frame(flag: number, content: Uint8Array) {
  const header = Buffer.alloc(5)
  header[0] = flag
  header.writeUInt32BE(content.length, 1)
  return Buffer.concat([header, content])
}

export function grpcError(route: Route, code: Code, message: string) {
  return route.fulfill({
    contentType: 'application/grpc-web+proto',
    body: frame(128, Buffer.from(`grpc-status: ${code}\r\ngrpc-message: ${encodeURIComponent(message)}\r\n`)),
  })
}

export function grpcSuccess(route: Route, message: Uint8Array) {
  return route.fulfill({
    contentType: 'application/grpc-web+proto',
    body: Buffer.concat([frame(0, message), frame(128, Buffer.from('grpc-status: 0\r\n'))]),
  })
}
