# Multi-stage Dockerfile for Sentinel Task Manager (Hub or Reverse Agent on Linux)
FROM node:22-bookworm-slim AS frontend-builder
WORKDIR /app/frontend-web
COPY frontend-web/package*.json ./
RUN npm ci
COPY frontend-web/ ./
RUN npm run build

FROM rust:1-bookworm AS backend-builder
WORKDIR /app/backend-rust
COPY backend-rust/Cargo.toml backend-rust/Cargo.lock* ./
COPY backend-rust/migrations ./migrations
COPY backend-rust/src ./src
RUN cargo build --release

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    procps \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /opt/sentinel
COPY --from=backend-builder /app/backend-rust/target/release/sentinel-taskmgr /usr/local/bin/sentinel-taskmgr
COPY --from=frontend-builder /app/frontend-web/dist /opt/sentinel/static-web
RUN mkdir -p /data

VOLUME ["/data"]
EXPOSE 9470

ENTRYPOINT ["/usr/local/bin/sentinel-taskmgr"]
CMD ["--bind", "0.0.0.0:9470", "--data-dir", "/data", "--static-dir", "/opt/sentinel/static-web"]
