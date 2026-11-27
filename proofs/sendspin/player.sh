#!/bin/sh
set -eu
set -- $(hostname -i)
address="$1"
exec sendspin daemon \
    --name "Patina Reference Player" \
    --interface "$address" \
    --audio-device default \
    --disable-mpris \
    --hardware-volume false \
    --settings-dir /tmp/sendspin-player
