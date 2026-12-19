#!/usr/bin/env bash
set -euo pipefail

MIME_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/mime/packages"
mkdir -p "$MIME_DIR"

cat > "$MIME_DIR/llir.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="text/x-llir">
    <comment>LLIR Source File</comment>
    <sub-class-of type="text/plain"/>
    <glob pattern="*.llir"/>
  </mime-type>
  <mime-type type="text/x-llh">
    <comment>LLIR Human-Readable Source File</comment>
    <sub-class-of type="text/plain"/>
    <glob pattern="*.llh"/>
  </mime-type>
</mime-info>
EOF

if command -v update-mime-database >/dev/null 2>&1; then
  update-mime-database "${XDG_DATA_HOME:-$HOME/.local/share}/mime"
fi

echo "Registered text/x-llir and text/x-llh in $MIME_DIR/llir.xml"
