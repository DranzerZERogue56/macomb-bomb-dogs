# The server image (design §16). Two steps: build the program, then copy just
# the program into a tiny image with no shell, running as a non-root user.
FROM rust:1.100.1-bookworm AS build
WORKDIR /src
COPY . .
# Queries were checked against the real tables when .sqlx/ was made (design R1).
ENV SQLX_OFFLINE=true
RUN cargo build --release --locked --bin lba-server
RUN mkdir -p /out/media

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /src/target/release/lba-server /usr/local/bin/lba-server
USER nonroot
# An empty folder the server may write to; a volume mounted here keeps that ownership.
COPY --from=build --chown=nonroot:nonroot /out/media /data/media
# Uploads, when MEDIA_STORE=folder (the default). Mount a volume here so they survive restarts.
ENV MEDIA_DIR=/data/media
# A server that hasn't been told otherwise runs with the live-site checks on.
ENV APP_ENV=production
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/lba-server"]
CMD ["serve"]
