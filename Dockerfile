# Built by the release workflow from the static Linux binaries in dist/linux-<arch>/.
#   docker run --rm -v "$PWD:/work" -e LEXIPLOY_TOKEN ghcr.io/lexiploy-dev/cli push
# Alpine keeps a shell and CA certificates, so the image also works as a CI job image.
FROM alpine:3.23
# Lets the MCP Registry verify that this image belongs to the server io.github.lexiploy-dev/cli.
LABEL io.modelcontextprotocol.server.name="io.github.lexiploy-dev/cli"
ARG TARGETARCH
COPY dist/linux-${TARGETARCH}/lexiploy /usr/local/bin/lexiploy
WORKDIR /work
ENTRYPOINT ["/usr/local/bin/lexiploy"]
CMD ["--help"]
