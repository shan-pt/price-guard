# Shared helpers for the deploy scripts. Sourced, not executed.
# Reads ONLY the named keys from .env (never `source .env`: that would run it as shell code
# and export everything to every child process).
env_get() {
  local key="$1"
  [ -f .env ] || return 0
  grep -E "^${key}=" .env | tail -n1 | cut -d= -f2- | sed -E 's/^"(.*)"$/\1/'
}
is_contract_id() { [[ "$1" =~ ^C[A-Z2-7]{55}$ ]]; }
