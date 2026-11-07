# Usage: lexe-cloud-tenant <start|stop|status|ip|run|desktop-url> <name> [args...]
#
#   run <name> [systemd-run options] <cmd...>
#       Runs <cmd> inside the tenant, as root unless given `--uid=agent`.
#
# Run as root on the host.

usage="usage: lexe-cloud-tenant <start|stop|status|ip|run|desktop-url> <name> [args...]"
cmd=${1:?$usage}
name=${2:?$usage}
shift 2

# Every declared tenant has a generated container config.
conf=/etc/nixos-containers/$name.conf
if [ ! -e "$conf" ]; then
  echo "no tenant named $name" >&2
  exit 1
fi

tenant_ip() {
  sed -n 's/^LOCAL_ADDRESS=//p' "$conf"
}

case $cmd in
start)
  # Pulls in lexe-cloud-home@<name>, which opens and mounts the home volume.
  systemctl start "container@$name"
  ;;
stop)
  # The home volume is closed once the container no longer needs it.
  systemctl stop "container@$name"
  ;;
status)
  # `systemctl status` exits nonzero for stopped units.
  systemctl --no-pager --lines=5 status "container@$name" "lexe-cloud-home@$name" || true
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
desktop-url)
  echo "http://$(tenant_ip):6080/vnc.html?autoconnect=1&resize=scale"
  ;;
*)
  echo "$usage" >&2
  exit 2
  ;;
esac
