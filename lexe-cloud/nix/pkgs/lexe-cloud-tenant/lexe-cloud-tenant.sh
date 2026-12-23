# Usage: lexe-cloud-tenant <status|ip|run|vnc> <slot> [args...]
#
#   run <slot> [systemd-run options] <cmd...>
#       Run <cmd> in the slot's container. The command runs as root by
#       default. Use `--uid=agent` to run as the desktop user.
#
# Run this helper as root on the host. Use `lexe-cloud status` to find the
# container's slot. hostd starts and stops containers.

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
  # The container's systemd starts without the system profile on PATH,
  # so set the command search path and the command's PATH.
  path=/run/wrappers/bin:/run/current-system/sw/bin
  exec systemd-run -q -M "$name" --wait --pipe --collect \
    --property=ExecSearchPath=$path --setenv=PATH=$path "$@"
  ;;
vnc)
  # Print the address of the desktop's VNC server. Only the host can reach it.
  echo "$(tenant_ip):5901"
  ;;
*)
  echo "$usage" >&2
  exit 2
  ;;
esac
