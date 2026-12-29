#!/usr/bin/env bash
# BuildWiz supplies the installed binary and a temporary home.
set -euo pipefail
"$1" --self-check
