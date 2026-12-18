FROM node:22-bookworm-slim AS deps
WORKDIR /opt/contract
COPY contract/package*.json ./
RUN npm ci --ignore-scripts --no-audit --no-fund

FROM node:22-bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends python3 gcc g++ libc6-dev openjdk-17-jdk-headless && rm -rf /var/lib/apt/lists/*
COPY --from=deps /opt/contract /opt/contract
COPY contract/hardhat.config.cjs contract/check.cjs /opt/contract/
COPY runner.py /opt/runner.py
ENV HOME=/work TMPDIR=/work PYTHONDONTWRITEBYTECODE=1
WORKDIR /work
USER 65534:65534
ENTRYPOINT ["python3","-I","/opt/runner.py"]
