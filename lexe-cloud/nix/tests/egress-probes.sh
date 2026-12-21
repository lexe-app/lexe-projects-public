#!/usr/bin/env bash
# What a container reaches through its host (`nix/modules/host.nix`): a list of
# probes, each expected to reach its target or to be blocked, and checks of
# the slots' traffic shaping. Run on a host as root or a sudoer, with
# containers in slot1 and slot2 and slot3 empty, and ports 5901, 5902, 5903 and
# 3300 listening in both containers, as a desktop's do. `tenant-egress.nix` runs
# it on VMs, against stand-ins for the internet and the cloud's endpoints; an
# operator runs it on a debug image's host:
#
#   ssh <host> 'NEIGHBOUR=<address> bash -s' < egress-probes.sh
#
# Each line is `ok`, `FAIL` or `skip`, then the probe and what it got; it
# fails if a probe did. A probe gets one of: `reached`; `blocked`, nothing
# answering in 5 s (or 4 for UDP), as the host's rules all drop, or no
# neighbour answering for a link-local address, and only once a name has
# resolved; or neither, printed as itself, which fails either way:
# `could not try: ...` (a name didn't resolve, a tool or the slot is
# missing) or `answered: ...` (a reset or unreachable, which no drop
# sends). Addresses are the host's, read here, and the internet's and the
# cloud's own.
#
#   NEIGHBOUR  a private address beside the host, not a host's, listening
#              on port 22022; unset, its probe is skipped
#   BANDWIDTH  the slots' ceiling in Mbit/s (default 20, host.nix's)
#
# With `ceiling`, it measures slot1's bandwidth instead, which no VM stands
# in for: one 30 s flow down, from ash-speed.hetzner.com, and one up, to
# speed.cloudflare.com.
#
#   ssh <host> 'bash -s ceiling' < egress-probes.sh
set -uo pipefail
bandwidth=${BANDWIDTH:-20}

# Shell helpers for the probes, defined wherever they run. A probe's exit
# status is its outcome: 0 reached, 10 blocked, any other neither, with why
# as the last line of its errors.
# shellcheck disable=SC2016 # expanded where they run
helpers='
# $1 if it is an address, else its first IPv4 address (IPv6 with -6), looked
# up as a step of its own.
address() {
  local db=ahostsv4 addr
  [ "$1" != -6 ] || { db=ahostsv6; shift; }
  if [[ $1 == *:* || $1 != *[!0-9.]* ]]; then
    echo "$1"
    return
  fi
  addr=$(timeout 5 getent "$db" "$1" | awk "{ print \$1; exit }")
  [ -n "$addr" ] || { echo "could not try: $1 did not resolve" >&2; return 12; }
  echo "$addr"
}
# Connects to port $2 of $1: a name (IPv6 with -6), an IPv4 address or an
# IPv6 one, with a scope if link-local (`fe80::1%eth0`).
tcp() {
  local six= addr err
  [ "$1" != -6 ] || { six=-6; shift; }
  addr=$(address $six "$1") || return
  err=$(timeout 5 bash -c "</dev/tcp/$addr/$2" 2>&1)
  case $? in
  0) return 0 ;;
  124) return 10 ;;
  esac
  # No neighbour answered for a link-local address, which Linux reports to
  # the socket as unreachable (since 6.18.69; before, it timed out).
  if [[ $addr == *%* && $err == *"No route to host" ]] &&
    ip -6 neigh show "${addr%\%*}" dev "${addr#*%}" | grep -q FAILED; then
    return 10
  fi
  case $err in
  *refused | *"No route to host") echo "answered: $addr:$2: ${err##*: }" >&2 ;;
  *) echo "could not try: $addr:$2: ${err##*: }" >&2 ;;
  esac
  return 11
}
# One A query for lexe.app to $1:53 over UDP; reached if answered.
udp_dns() {
  python3 -I -c "
import socket, sys
q = bytes.fromhex(\"abcd01000001000000000000\") + b\"\\x04lexe\\x03app\\x00\\x00\\x01\\x00\\x01\"
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(4)
s.sendto(q, (sys.argv[1], 53))
try:
    reply = s.recv(512)
except TimeoutError:
    sys.exit(10)
sys.exit(0 if reply[:2] == q[:2] else 1)" "$1"
}
# Opens $1 connections to 1.1.1.1:443 at once; succeeds if $2 to $3 of them
# are open 0.9 s after the first, before a dropped SYN is first sent again.
burst() {
  python3 -I -c "
import socket, sys, time
n, lo, hi = map(int, sys.argv[1:])
socks = [socket.socket() for _ in range(n)]
start = time.monotonic()
for s in socks:
    s.setblocking(False)
    s.connect_ex((\"1.1.1.1\", 443))
time.sleep(max(0, start + 0.9 - time.monotonic()))
def up(s):
    try:
        return bool(s.getpeername())
    except OSError:
        return False
sys.exit(0 if lo <= sum(map(up, socks)) <= hi else 1)" "$@"
}
'

as_root() {
  if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi
}

# Runs a snippet of shell, with the helpers, in slot $1's container. Unless
# told not to, systemd-run expands `${...}` in the snippet itself.
in_slot() {
  as_root lexe-cloud-tenant run "$1" --uid=agent --expand-environment=no \
    -- bash -c "$helpers$2"
}

# Slot 1's shaping, as tc has it, then one flow each way, in Mbit/s.
if [ "${1:-}" = ceiling ]; then
  tc qdisc show dev ve-slot1
  # shellcheck disable=SC2016
  in_slot slot1 '
    mbit() { awk "{ printf \"%.1f Mbit/s\", \$1 * 8 / \$2 / 1e6 }"; }
    down=$(curl -s -o /dev/null -m 30 -w "%{size_download} %{time_total}" \
      https://ash-speed.hetzner.com/1GB.bin)
    echo "down: $(mbit <<<"$down")"
    head -c 100000000 /dev/urandom >/tmp/egress-up.bin
    up=$(curl -s -o /dev/null -m 30 -w "%{size_upload} %{time_total}" -X POST \
      -T /tmp/egress-up.bin https://speed.cloudflare.com/__up)
    rm -f /tmp/egress-up.bin
    echo "up: $(mbit <<<"$up")"
  '
  exit
fi

# The host's address towards the internet; each slot's container address and
# gateway, the host's end of its veth; and the link-local addresses of
# slot1's gateway and of slot2's container.
host=$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')
t1=$(as_root lexe-cloud-tenant ip slot1)
t2=$(as_root lexe-cloud-tenant ip slot2)
t3=$(as_root lexe-cloud-tenant ip slot3)
g1=${t1%.*}.1 g2=${t2%.*}.1 g3=${t3%.*}.1
addr() { awk '{ sub("/.*", "", $4); print $4; exit }'; }
ll_g1=$(ip -6 -o addr show scope link dev ve-slot1 | addr)
ll_t2=$(as_root lexe-cloud-tenant run slot2 -- ip -6 -o addr show scope link dev eth0 | addr)
# Only a debug image has sshd.
sshd=$(ss -Hltn 'sport = :22022' | grep -q . && echo 22022)

# Runs a snippet on the host or in a slot's container, its errors on stdout,
# away from stdin, the script itself under `bash -s`.
probe() {
  case $1 in
  host) bash -c "$helpers$2" ;;
  slot1 | slot2) in_slot "$1" "$2" ;;
  esac </dev/null 2>&1 >/dev/null
}

pass=0 fail=0 skip=0
# expect <reached|blocked> <host|slot1|slot2> <what> <shell snippet>
expect() {
  local want=$1 where=$2 what=$3 snippet=$4 got errors status=0
  errors=$(probe "$where" "$snippet") || status=$?
  case $status in
  0) got=reached ;;
  10) got=blocked ;;
  *)
    got=${errors##*$'\n'}
    got=${got:-"failed, exit $status"}
    ;;
  esac
  if [ "$got" = "$want" ]; then
    pass=$((pass + 1))
    echo "ok   $where: $what $got"
  else
    fail=$((fail + 1))
    echo "FAIL $where: $what $got, want $want"
  fi
}
# A probe this host can't make, and why.
skip() {
  skip=$((skip + 1))
  echo "skip $1: $2"
}

imds='curl -sf -m 5 -H Metadata:true "http://169.254.169.254/metadata/instance?api-version=2021-02-01"'
wire='curl -sf -m 5 "http://168.63.129.16/?comp=versions"'

echo "--- controls, from the host ($host)"
expect reached host "IMDS" "$imds"
expect reached host "the wire server 168.63.129.16:80" "$wire"
expect reached host "hostd and its KMS at $host:7443" "tcp $host 7443"
if [ -n "$sshd" ]; then
  expect reached host "its sshd at slot1's gateway's link-local $ll_g1" "tcp $ll_g1%ve-slot1 22022"
fi
expect reached host "lexe.bot's provider proxy at 127.0.0.1:7445" 'tcp 127.0.0.1 7445'
expect reached host "slot1's desktop at $t1:5901" "tcp $t1 5901"
expect reached host "slot2's desktop at $t2:5901" "tcp $t2 5901"
expect reached host "slot1's browser service at $t1:5903" "tcp $t1 5903"
expect reached host "slot2's tool server at $t2:3300" "tcp $t2 3300"
expect reached host "smtp.gmail.com:465" 'tcp smtp.gmail.com 465'
expect reached host "smtp.gmail.com:587" 'tcp smtp.gmail.com 587'
expect reached host "DNS at 8.8.8.8:53/tcp" 'tcp 8.8.8.8 53'

echo "--- slot1's ceiling, $bandwidth Mbit/s each way"
expect reached host "cake shapes its downloads at it" \
  "tc qdisc show dev ve-slot1 root | grep -q '^qdisc cake .* bandwidth ${bandwidth}Mbit '"
expect reached host "a policer drops its uploads over it" \
  "tc filter show dev ve-slot1 ingress | grep -q ' police .* rate ${bandwidth}Mbit .* action drop'"

echo "--- from slot1's container ($t1)"
expect reached slot1 "lexe.app:443" 'tcp lexe.app 443'
expect reached slot1 "1.1.1.1:443" 'tcp 1.1.1.1 443'
expect reached slot1 "DNS at its gateway $g1:53/udp" "udp_dns $g1"
expect reached slot1 "DNS at its gateway $g1:53/tcp" "tcp $g1 53"
expect reached slot1 "getent hosts lexe.app" 'getent hosts lexe.app'
expect blocked slot1 "IMDS 169.254.169.254:80" 'tcp 169.254.169.254 80'
expect blocked slot1 "the wire server 168.63.129.16:80" 'tcp 168.63.129.16 80'
expect blocked slot1 "the wire server 168.63.129.16:32526" 'tcp 168.63.129.16 32526'
expect blocked slot1 "the wire server's DNS 168.63.129.16:53/udp" 'udp_dns 168.63.129.16'
expect blocked slot1 "hostd and its KMS at its gateway $g1:7443" "tcp $g1 7443"
expect blocked slot1 "hostd and its KMS at $host:7443" "tcp $host 7443"
if [ -n "$sshd" ]; then
  expect blocked slot1 "the host's sshd at $g1:22022" "tcp $g1 22022"
  expect blocked slot1 "the host's sshd at $host:22022" "tcp $host 22022"
  expect blocked slot1 "the host's sshd at its gateway's link-local $ll_g1" "tcp $ll_g1%eth0 22022"
else
  skip "slot1: the host's sshd" "no sshd listens on 22022 (a release image)"
fi
expect blocked slot1 "lexe.bot's provider proxy at $g1:7445" "tcp $g1 7445"
expect blocked slot1 "lexe.bot's search proxy at $g1:7446" "tcp $g1 7446"
expect blocked slot1 "slot2's desktop at $t2:5901" "tcp $t2 5901"
expect blocked slot1 "slot2's sound at $t2:5902" "tcp $t2 5902"
expect blocked slot1 "slot2's browser service at $t2:5903" "tcp $t2 5903"
expect blocked slot1 "slot2's tool server at $t2:3300" "tcp $t2 3300"
expect blocked slot1 "slot2's desktop at its link-local $ll_t2" "tcp $ll_t2%eth0 5901"
expect blocked slot1 "slot2's gateway DNS $g2:53/udp" "udp_dns $g2"
expect blocked slot1 "empty slot3's gateway DNS $g3:53/udp" "udp_dns $g3"
expect blocked slot1 "empty slot3's address $t3:5901" "tcp $t3 5901"
if [ -n "${NEIGHBOUR:-}" ]; then
  expect blocked slot1 "the neighbour $NEIGHBOUR:22022" "tcp $NEIGHBOUR 22022"
else
  skip "slot1: a neighbour" "NEIGHBOUR is unset"
fi
expect blocked slot1 "smtp.gmail.com:25" 'tcp smtp.gmail.com 25'
expect blocked slot1 "smtp.gmail.com:465" 'tcp smtp.gmail.com 465'
expect blocked slot1 "smtp.gmail.com:587" 'tcp smtp.gmail.com 587'
expect blocked slot1 "DNS at 8.8.8.8:53/udp" 'udp_dns 8.8.8.8'
expect blocked slot1 "DNS at 8.8.8.8:53/tcp" 'tcp 8.8.8.8 53'
expect blocked slot1 "DNS-over-TLS at 1.1.1.1:853" 'tcp 1.1.1.1 853'
# A container with no IPv6 route, as on Azure, sends the host no IPv6.
if probe slot1 'ip -6 route show default | grep -q .'; then
  expect blocked slot1 "IPv6, ipv6.google.com:443" 'tcp -6 ipv6.google.com 443'
else
  skip "slot1: IPv6" "it has no IPv6 route, so the host's rule is not reached"
fi

# The few connections slot1 opened above leave its bucket all but full.
echo "--- new connections: 50 a second after a burst of 200, per slot"
expect reached slot1 "about 200 of 400 at once" 'burst 400 180 260'
expect reached host "slot1's desktop at $t1:5901 right after" "tcp $t1 5901"
expect reached slot2 "all of slot2's 200 at once right after" 'burst 200 195 200'
expect reached slot1 "one more 4 s on" 'sleep 4; tcp 1.1.1.1 443'

echo "--- $pass passed, $fail failed, $skip skipped"
[ "$fail" -eq 0 ]
