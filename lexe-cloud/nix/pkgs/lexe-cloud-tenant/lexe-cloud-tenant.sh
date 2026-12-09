# Usage: lexe-cloud-tenant <status|ip|run|vnc> <slot> [args...]
#
#   run <slot> [systemd-run options] <cmd...>
#       Runs <cmd> inside the slot's container, as root unless given
#       `--uid=agent`.
#
# hostd starts and stops containers; `lexe-cloud status` shows which slot a
# container is in. Run as root on the host.

usage="usage: lexe-cloud-tenant <status|ip|run|vnc> <slot> [args...]"
cmd=${1:?$usage}
name=${2:?$usage}
shift 2

# Every declared slot has a generated container config.
conf=/etc/nixos-containers/$name.conf
if [ ! -e "$conf" ]; then
  echo "no tenant slot named $name" >&2
  exit 1
fi

tenant_ip() {
  sed -n 's/^LOCAL_ADDRESS=//p' "$conf"
}

case $cmd in
status)
  # `systemctl status` exits nonzero for stopped units.
  systemctl --no-pager --lines=5 status "container@$name" || true
  ;;
ip)
  tenant_ip
  ;;
run)
  # The container's PID 1 has no system profile on its PATH, which is
  # where systemd would look up <cmd>.
  path=/run/wrappers/bin:/run/current-system/sw/bin
  exec systemd-run -q -M "$name" --wait --pipe --collect \
    --property=ExecSearchPath=$path --setenv=PATH=$path "$@"
  ;;
vnc)
  # The desktop's VNC server, which only the host reaches.
  echo "$(tenant_ip):5901"
  ;;
*)
  echo "$usage" >&2
  exit 2
  ;;
esac
