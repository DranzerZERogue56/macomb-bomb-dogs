# The server image (design §16). Two steps: build the program, then copy just
# the program into a tiny image with no shell, running as a non-root user.
FROM rust:1.100.1-bookworm AS build
WORKDIR /src
COPY . .
# Queries were checked against the real tables when .sqlx/ was made (design R1).
ENV SQLX_OFFLINE=true
RUN cargo build --release --locked --bin lba-server

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /src/target/release/lba-server /usr/local/bin/lba-server
USER nonroot
# Team photos until Cloudflare R2 (Phase 5). Mount a volume here so they survive restarts.
ENV MEDIA_DIR=/data/media
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/lba-server"]
CMD ["serve"]
