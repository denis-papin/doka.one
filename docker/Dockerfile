# One image for all the doka servers: compose.yaml chooses the binary to run.
# The build context is the folder of Linux binaries prepared by setup.sh.
FROM ubuntu:24.04

COPY key-manager session-manager admin-server document-server file-server doka-cli /usr/local/bin/

USER 1000:1000
WORKDIR /tmp
