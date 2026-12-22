# Dev/CI tools image: Rust plus the database and audit tools.
# Used only for building and testing, never shipped.
FROM rust:1.100.1-bookworm
RUN rustup component add rustfmt clippy \
 && curl -L --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/cargo-bins/cargo-binstall/main/install-from-binstall-release.sh | bash \
 && cargo binstall -y --locked sqlx-cli cargo-deny cargo-audit \
 && apt-get update && apt-get install -y --no-install-recommends postgresql-client && rm -rf /var/lib/apt/lists/*
WORKDIR /work/backend
