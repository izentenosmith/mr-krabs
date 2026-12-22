#!/bin/bash
# Decides how a macOS build is signed (DEC-901 Q2, Q-release-build-2):
#   none of the six signing secrets set → prints "adhoc"
#   all six set                         → prints "developer-id"
#   some but not all                    → exit 1, naming the missing secrets (never values)
# An empty value counts as absent: that is how GitHub passes a secret that does not exist.
set -u

names="APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_API_ISSUER APPLE_API_KEY APPLE_API_KEY_P8"
present=0
missing=""
for name in $names; do
  if [ -n "$(printenv "$name" 2>/dev/null)" ]; then
    present=$((present + 1))
  else
    missing="$missing $name"
  fi
done

case "$present" in
  0) echo adhoc ;;
  6) echo developer-id ;;
  *)
    echo "partial signing secrets: $present of 6 set; missing:$missing" >&2
    echo "set all six for Developer ID signing, or none for an ad-hoc build" >&2
    exit 1
    ;;
esac
