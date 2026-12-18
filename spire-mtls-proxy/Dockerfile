# No prebuilt image: the Supervisor builds the add-on directly on the VM.
# spire-agent is statically linked (pure Go), ghostunnel-alpine is
# musl-compatible — both run on the alpine-based HA base image.
FROM ghcr.io/spiffe/spire-agent:1.14.2 AS spire
FROM docker.io/ghostunnel/ghostunnel:v1.12.0-alpine@sha256:c9d3a309429765bf6259ea292049065987ed25d65de7b2fcad31580ce5b5e6dd AS ghostunnel

FROM ghcr.io/home-assistant/base:latest
COPY --from=spire /opt/spire/bin/spire-agent /usr/local/bin/spire-agent
COPY --from=ghostunnel /usr/bin/ghostunnel /usr/local/bin/ghostunnel
COPY run.sh /
RUN chmod a+x /run.sh
CMD ["/run.sh"]
