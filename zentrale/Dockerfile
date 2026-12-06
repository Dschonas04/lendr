# Spreadr-Zentrale als Container. Gebaut im Release (veroeffentlichen.yml) aus den fertigen
# Programmen: spreadr-zentrale-linux-<arch> und agenten/ (Spreadr für Windows, macOS, Linux,
# deren Prüfsummen auch in der Zentrale stecken).
#
#   docker run -d --name spreadr-zentrale --network host \
#     -v spreadr-zentrale:/daten -v /srv/llama:/llama \
#     -e LLAMA_URL=http://127.0.0.1:8080 ghcr.io/dschonas04/spreadr-zentrale
#
# Host-Netz, damit Agenten die Zentrale per mDNS finden. Erstes Passwort: /daten/erstes-passwort.txt
FROM alpine:3.24
ARG TARGETARCH
RUN apk add --no-cache ca-certificates tzdata \
 && adduser -D -H -u 10001 zentrale \
 && mkdir -p /daten /llama && chown zentrale /daten
COPY --chmod=755 spreadr-zentrale-linux-${TARGETARCH} /usr/local/bin/spreadr-zentrale
COPY --chmod=755 agenten/ /agenten/
ENV TZ=Europe/Berlin \
    ZENTRALE_ADRESSE=0.0.0.0:8430 \
    ZENTRALE_AGENTEN=0.0.0.0:50054 \
    ZENTRALE_DATEN=/daten \
    ZENTRALE_AGENTEN_ORDNER=/agenten \
    ZENTRALE_TLS=an \
    LLAMA_URL=http://127.0.0.1:8080 \
    LLAMA_MODELLE=/llama/models \
    VERBUND_INI=/llama/verbund.ini \
    LLAMA_DIENST=
USER zentrale
VOLUME /daten
EXPOSE 8430 50054
HEALTHCHECK --interval=30s --timeout=5s CMD wget -q --no-check-certificate -O /dev/null https://127.0.0.1:8430/statisch/zeichen.svg || exit 1
ENTRYPOINT ["/usr/local/bin/spreadr-zentrale"]
