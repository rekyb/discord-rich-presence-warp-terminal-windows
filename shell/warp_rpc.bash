# Warp Discord Rich Presence: status writer for Git Bash (and WSL).
# Add to ~/.bashrc:   source "/c/path/to/repo/shell/warp_rpc.bash"
#
# WSL: set RPC_STATUS_FILE before sourcing, pointing at the Windows file, e.g.
#   export RPC_STATUS_FILE="/mnt/c/Users/<you>/AppData/Local/warp_rpc/status.json"

if [ -z "$RPC_STATUS_FILE" ] && [ -n "$LOCALAPPDATA" ] && command -v cygpath >/dev/null 2>&1; then
  RPC_STATUS_FILE="$(cygpath -u "$LOCALAPPDATA")/warp_rpc/status.json"
fi
__warp_rpc_last=""

__warp_rpc_precmd() {
  [ -n "$RPC_STATUS_FILE" ] || return
  [ "$PWD" = "$__warp_rpc_last" ] && return
  __warp_rpc_last="$PWD"
  local cwd="$PWD"
  if command -v cygpath >/dev/null 2>&1; then cwd="$(cygpath -w "$PWD")"
  elif command -v wslpath >/dev/null 2>&1; then cwd="$(wslpath -w "$PWD" 2>/dev/null || echo "$PWD")"
  fi
  cwd="${cwd//\\/\\\\}"; cwd="${cwd//\"/\\\"}"   # JSON-escape \ and "
  mkdir -p "$(dirname "$RPC_STATUS_FILE")"
  printf '{"cwd":"%s","shell":"bash","ts":%s}\n' "$cwd" "$(date +%s)" > "$RPC_STATUS_FILE"
}

case ";${PROMPT_COMMAND};" in
  *";__warp_rpc_precmd;"*) ;;
  *) PROMPT_COMMAND="__warp_rpc_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}" ;;
esac
