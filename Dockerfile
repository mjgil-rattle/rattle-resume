# rattle-resume container image: the release CLI plus Poppler for the audit.
#
#   docker build -t rattle-resume .
#   docker run --rm -v "$PWD":/work -w /work rattle-resume \
#     export-pdf --input examples/resume.json --out resume.pdf
#
# The proved checker is an x86-64 Linux executable; on an x86-64 image it runs
# directly (`--rattle-checker /app/prebuilt/resume_rattle_check-linux-x86_64`).
# On another architecture run it with qemu-user (`scripts/run-checker.sh`).
FROM rust:1.94.1 AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends poppler-utils ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /src/target/release/rattle-resume /usr/local/bin/rattle-resume
COPY LICENSE THIRD_PARTY_NOTICES.md README.md /app/
COPY prebuilt /app/prebuilt
COPY themes /app/themes
ENTRYPOINT ["rattle-resume"]
