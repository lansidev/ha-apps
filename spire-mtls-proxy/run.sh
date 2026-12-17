#!/usr/bin/with-contenv bashio
# shellcheck shell=bash
set -e

SPIRE_DIR=/data/spire
SOCKET=/run/spire/agent.sock
mkdir -p "${SPIRE_DIR}/data" /run/spire

# --- Read & validate options ---------------------------------------------
SERVER_ADDRESS=$(bashio::config 'spire_server_address')
SERVER_PORT=$(bashio::config 'spire_server_port')
TRUST_DOMAIN=$(bashio::config 'trust_domain')
TARGET=$(bashio::config 'target')
ALLOW_URI=$(bashio::config 'allow_uri')
LOG_LEVEL=$(bashio::config 'log_level')

# PEMs live as files in /ssl (placed there via Samba/SSH) — copy them to
# /data so the key gets restrictive permissions and the add-on runs
# independently of the read-only /ssl mount.
CERT_SRC="/ssl/$(bashio::config 'bootstrap_cert_file')"
KEY_SRC="/ssl/$(bashio::config 'bootstrap_key_file')"
BUNDLE_SRC="/ssl/$(bashio::config 'trust_bundle_file')"

for f in "${CERT_SRC}" "${KEY_SRC}" "${BUNDLE_SRC}"; do
    [ -f "${f}" ] || bashio::exit.nok "File '${f}' missing — place the PEM into /ssl/ (Samba/SSH), see README.md"
    grep -q 'BEGIN' "${f}" || bashio::exit.nok "File '${f}' is not a PEM"
done

cp "${CERT_SRC}"   "${SPIRE_DIR}/node.crt.pem"
cp "${KEY_SRC}"    "${SPIRE_DIR}/node.key.pem"
cp "${BUNDLE_SRC}" "${SPIRE_DIR}/bootstrap-bundle.pem"
chmod 600 "${SPIRE_DIR}/node.key.pem"

# Optional /etc/hosts entry in case the VM cannot resolve *.lab42.sh.
# server_address stays the DNS name: only then does the TLS handshake carry
# the SNI the internal-gateway uses for passthrough routing.
SPIRE_IP=$(bashio::config 'spire_server_ip')
if bashio::var.has_value "${SPIRE_IP}"; then
    echo "${SPIRE_IP} ${SERVER_ADDRESS}" >> /etc/hosts
    bashio::log.info "/etc/hosts: ${SPIRE_IP} ${SERVER_ADDRESS}"
fi

# --- spire-agent ----------------------------------------------------------
cat > /etc/spire-agent.conf <<EOF
agent {
  data_dir = "${SPIRE_DIR}/data"
  log_level = "${LOG_LEVEL}"
  server_address = "${SERVER_ADDRESS}"
  server_port = "${SERVER_PORT}"
  socket_path = "${SOCKET}"
  trust_bundle_path = "${SPIRE_DIR}/bootstrap-bundle.pem"
  trust_domain = "${TRUST_DOMAIN}"
  rebootstrap_mode = "auto"
}

plugins {
  NodeAttestor "x509pop" {
    plugin_data {
      private_key_path = "${SPIRE_DIR}/node.key.pem"
      certificate_path = "${SPIRE_DIR}/node.crt.pem"
    }
  }
  KeyManager "disk" {
    plugin_data {
      directory = "${SPIRE_DIR}/data"
    }
  }
  WorkloadAttestor "unix" {
    plugin_data {}
  }
}
EOF

bashio::log.info "Starting spire-agent (server ${SERVER_ADDRESS}:${SERVER_PORT}, trust domain ${TRUST_DOMAIN})"
spire-agent run -config /etc/spire-agent.conf &
AGENT_PID=$!

for _ in $(seq 1 60); do
    [ -S "${SOCKET}" ] && break
    kill -0 "${AGENT_PID}" 2>/dev/null || bashio::exit.nok "spire-agent died on startup — check the log (attestation? network to ${SERVER_ADDRESS}?)"
    sleep 1
done
[ -S "${SOCKET}" ] || bashio::exit.nok "Workload API socket did not come up (60s)"

# --- ghostunnel server ----------------------------------------------------
# Waits internally for the first SVID (entry propagation can take a few
# seconds) and then rotates automatically from the Workload API.
bashio::log.info "Starting ghostunnel server :8443 -> ${TARGET} (allow ${ALLOW_URI})"
ghostunnel server \
    --use-workload-api-addr "unix://${SOCKET}" \
    --listen 0.0.0.0:8443 \
    --target "${TARGET}" \
    --unsafe-target \
    --allow-uri "${ALLOW_URI}" &
GT_PID=$!

# If either process dies the container exits — the Supervisor restarts it
# (enable the add-on's Watchdog toggle).
wait -n "${AGENT_PID}" "${GT_PID}"
exit 1
