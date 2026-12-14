# The warm-start container: CRIU built from a pinned release commit on Ubuntu 24.04 (which packages no CRIU).
# Run privileged (CRIU needs CAP_SYS_ADMIN/CAP_CHECKPOINT_RESTORE and ptrace); only the mc-hyper checkout is mounted.
FROM ubuntu:24.04
ARG CRIU_COMMIT=2b7ac603cda31d015d91c856c34c557cb2300e7d
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
      git ca-certificates build-essential pkg-config python3 protobuf-c-compiler libprotobuf-c-dev libprotobuf-dev \
      protobuf-compiler python3-protobuf libnl-3-dev libnl-route-3-dev libnet1-dev libcap-dev libbsd-dev libaio-dev \
      libgnutls28-dev libnftables-dev libdrm-dev uuid-dev iproute2 util-linux procps \
  && git clone -q https://github.com/checkpoint-restore/criu.git /src/criu && cd /src/criu && git checkout -q "$CRIU_COMMIT" \
  && make -j"$(nproc)" criu >/dev/null && install -m 0755 criu/criu /usr/local/sbin/criu \
  && cd / && rm -rf /src/criu && apt-get purge -y -qq git build-essential >/dev/null && apt-get autoremove -y -qq >/dev/null \
  && rm -rf /var/lib/apt/lists/*
