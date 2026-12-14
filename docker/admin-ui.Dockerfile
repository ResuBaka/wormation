# Static Admin UI served by nginx, which also proxies gRPC-Web to the server.
FROM node:24-slim AS build
WORKDIR /src
RUN corepack enable
COPY package.json pnpm-workspace.yaml pnpm-lock.yaml ./
COPY admin-ui/package.json admin-ui/
COPY docs/package.json docs/
RUN pnpm install --frozen-lockfile --filter @wormation/admin-ui
COPY admin-ui/index.html admin-ui/tsconfig.json admin-ui/vite.config.ts admin-ui/playwright.config.ts admin-ui/
COPY admin-ui/e2e admin-ui/e2e
COPY admin-ui/public admin-ui/public
COPY admin-ui/src admin-ui/src
RUN pnpm -C admin-ui build

FROM nginx:1-alpine
ENV WORMATION_API_UPSTREAM=server:8080
COPY docker/nginx.conf /etc/nginx/templates/default.conf.template
COPY --from=build /src/admin-ui/dist /usr/share/nginx/html
COPY LICENSE admin-ui/public/licenses/THIRD_PARTY_LICENSES.txt /licenses/
