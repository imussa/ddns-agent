FROM python:3.12-slim

# 用 uv 管理依赖；镜像里直接装 uv，避免依赖 ghcr.io
ARG PIP_INDEX=https://pypi.tuna.tsinghua.edu.cn/simple
RUN pip install --no-cache-dir -i "$PIP_INDEX" uv==0.7.13

WORKDIR /app

COPY pyproject.toml uv.lock ./
COPY src ./src

ENV UV_DEFAULT_INDEX=$PIP_INDEX \
    UV_HTTP_TIMEOUT=60 \
    PYTHONUNBUFFERED=1

RUN uv sync --frozen --no-dev

ENV PATH="/app/.venv/bin:$PATH"

EXPOSE 8080

CMD ["ddns-server", "run"]
