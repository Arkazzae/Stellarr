#!/usr/bin/env bash
# Uses a built image the way a person would, on a fresh data volume: waits for
# it to be healthy, takes the setup code from its log, founds the owner through
# nginx, signs in, posts a message and sees it arrive over the hub's WebSocket,
# uploads a file and downloads it back, posts through an incoming webhook and
# checks that the request log hides its secret, connects a bot worker's socket
# to /hubs/bots with its token and reads `ready`, makes a full backup, restores
# it with the operator's tool and a restart, signs in again, and runs `stellarr
# status`. The webhook and bot legs go through the bundled nginx over HTTPS, as
# a worker on the public address would. A sibling container on the instance's
# Docker network then opens /hubs/bots over plain HTTP, asks for what a bot
# reads and for the connection of its sound, which nginx serves to a private
# peer, and is redirected everywhere else; a peer outside the private ranges,
# and a peer listed as a trusted proxy, are redirected there too.
# A message written after the backup must be gone after the restore, so that a
# restore that did nothing fails.
#
#   STELLARR_SMOKE_IMAGE=stellarr:ci bash infra/tests/smoke.test.sh
#
# STELLARR_SMOKE_IMAGE   the image to run (default stellarr:ci)
# STELLARR_SMOKE_NAME    the container's name; its volume is NAME-data (default
#                        stellarr-smoke)
# STELLARR_SMOKE_PORT    the host port nginx's HTTPS is published on, on
#                        loopback only (default 8444)
# STELLARR_SMOKE_LIMITS  extra arguments for docker run, such as
#                        "--memory 512m --cpus 1", to see the instance in a small
#                        machine (default none)
# STELLARR_SMOKE_KEEP    set to anything to keep the container, the volume and
#                        the work folder, for someone who wants to look
#
# After the steps it prints the container's memory, peak and current, and the
# resident memory of every process in it, between MEMORY lines that are easy to
# find in a log. The numbers decide nothing; only a failed step fails the run.
#
# Needs docker, curl and python3 (its standard library only).
set -Eeuo pipefail

image="${STELLARR_SMOKE_IMAGE:-stellarr:ci}"
name="${STELLARR_SMOKE_NAME:-stellarr-smoke}"
port="${STELLARR_SMOKE_PORT:-8444}"
read -r -a limits <<<"${STELLARR_SMOKE_LIMITS:-}"
volume="$name-data"
network="$name-net"
public_network="$name-public"
base="https://localhost:$port"
work="$(mktemp -d "${TMPDIR:-/tmp}/stellarr-smoke.XXXXXX")"
jar="$work/cookies"
password='Passw0rd!2026'
step=''

cleanup() {
  local status=$?
  if [[ $status -ne 0 ]]; then
    echo "FAIL at: $step" >&2
    docker logs "$name" 2>&1 | tail -n 60 >&2 || true
  fi
  if [[ -n ${STELLARR_SMOKE_KEEP:-} ]]; then
    echo "Kept container $name, volume $volume and $work." >&2
  else
    docker rm -f "$name" >/dev/null 2>&1 || true
    docker volume rm "$volume" >/dev/null 2>&1 || true
    docker network rm "$network" "$public_network" >/dev/null 2>&1 || true
    rm -rf "$work"
  fi
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

fail() {
  echo "$*" >&2
  exit 1
}

# curl as the web client calls: the client headers the instance asks for and
# the origin the address says. Writes the body to $work/body and prints the
# status.
call() {
  local method=$1 path=$2
  shift 2
  curl -ksS -X "$method" -o "$work/body" -w '%{http_code}' \
    -b "$jar" -c "$jar" \
    -H 'X-Stellarr-Client: web' -H 'X-Stellarr-Client-Version: 2.0.0' \
    -H "Origin: $base" "$@" "$base$path"
}

expect_status() {
  local want=$1 got
  shift
  got=$(call "$@") || fail "$2 could not be reached."
  [[ $got == "$want" ]] || fail "$1 $2 answered $got, not $want: $(head -c 400 "$work/body")"
}

# A member of the JSON body of the last call, by its path such as user.id.
field() {
  python3 -I -c '
import json, sys
value = json.load(open(sys.argv[1]))
for part in sys.argv[2].split("."):
    value = value[int(part)] if part.isdigit() else value[part]
print(value)' "$work/body" "$1"
}

started_at() { docker inspect -f '{{.State.StartedAt}}' "$name"; }

# Waits until the container, started after $1 (its StartedAt before), is healthy.
wait_healthy() {
  local before=$1 status=''
  for _ in $(seq 1 90); do
    status=$(docker inspect -f '{{.State.Health.Status}}' "$name")
    if [[ $(started_at) != "$before" && $status == healthy ]]; then
      return 0
    fi
    [[ $status != unhealthy ]] || break
    sleep 2
  done
  fail "The container is $status, not healthy."
}

sign_in() {
  : >"$jar"
  expect_status 200 POST /api/auth/login -H 'Content-Type: application/json' \
    -d "{\"username\":\"owner\",\"password\":\"$password\"}"
}

# Waits for the next MessageCreated record of the hub that holds $1 in its
# text, over the TLS WebSocket nginx serves, with the session cookie. Prints
# READY when it listens and OK when the record came.
listen_script='
import socket, ssl, struct, sys, json, time, base64, os
port, cookie, marker = int(sys.argv[1]), sys.argv[2], sys.argv[3]
context = ssl.create_default_context()
context.check_hostname = False
context.verify_mode = ssl.CERT_NONE
raw = socket.create_connection(("localhost", port), timeout=20)
sock = context.wrap_socket(raw, server_hostname="localhost")
key = base64.b64encode(os.urandom(16)).decode()
sock.sendall((
    "GET /hubs/app HTTP/1.1\r\nHost: localhost:%d\r\nUpgrade: websocket\r\n"
    "Connection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: %s\r\n"
    "Sec-WebSocket-Protocol: stellarr.v1\r\n"
    "Origin: https://localhost:%d\r\nCookie: %s\r\n\r\n" % (port, key, port, cookie)
).encode())
head = b""
while not head.endswith(b"\r\n\r\n"):
    chunk = sock.recv(1)
    if not chunk:
        sys.exit("the hub closed the upgrade: %r" % head)
    head += chunk
if b" 101 " not in head.split(b"\r\n")[0]:
    sys.exit("the hub refused the upgrade: %r" % head)
if b"\r\nsec-websocket-protocol: stellarr.v1\r\n" not in head.lower():
    sys.exit("the hub did not select stellarr.v1: %r" % head)

def send(opcode, payload):
    mask = os.urandom(4)
    sock.sendall(bytes([0x80 | opcode, 0x80 | len(payload)]) + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))

def read(n):
    data = b""
    while len(data) < n:
        chunk = sock.recv(n - len(data))
        if not chunk:
            raise EOFError
        data += chunk
    return data

ready = False
clock_answered = False
deadline = time.time() + 30
sock.settimeout(5)
while time.time() < deadline:
    try:
        first, second = read(2)
    except socket.timeout:
        continue
    length = second & 0x7F
    if length == 126:
        length = struct.unpack(">H", read(2))[0]
    elif length == 127:
        length = struct.unpack(">Q", read(8))[0]
    payload = read(length)
    if first & 0x0F == 9:
        send(0xA, payload)
        continue
    if first & 0x0F != 1:
        continue
    record = json.loads(payload)
    if not ready:
        if record.get("type") != "ready":
            sys.exit("the first native message must be ready: %r" % record)
        ready = True
        send(1, b"{\"type\":\"call\",\"id\":1,\"method\":\"GetRtcClock\",\"args\":[]}")
        continue
    if record.get("id") == 1:
        if record.get("type") != "result" or not isinstance(record.get("value"), int):
            sys.exit("GetRtcClock failed: %r" % record)
        clock_answered = True
        print("READY", flush=True)
        continue
    if clock_answered and record.get("type") == "event" and record.get("name") == "MessageCreated" and marker in json.dumps(record.get("data")):
        print("OK", flush=True)
        sys.exit(0)
sys.exit("no MessageCreated with the marker within 30 seconds" if clock_answered else "GetRtcClock did not answer")
'

# Opens /hubs/bots over the TLS WebSocket nginx serves, as a worker does: the
# token in an Authorization header, the subprotocol stellarr.bot.v1, no cookie
# and no Origin. Prints READY when the first frame is `ready`, then idles on the
# open socket for three seconds and prints OPEN if the connection stayed up.
bot_script='
import socket, ssl, struct, sys, json, time, base64, os
port, token = int(sys.argv[1]), sys.argv[2]
context = ssl.create_default_context()
context.check_hostname = False
context.verify_mode = ssl.CERT_NONE
raw = socket.create_connection(("localhost", port), timeout=20)
sock = context.wrap_socket(raw, server_hostname="localhost")
key = base64.b64encode(os.urandom(16)).decode()
sock.sendall((
    "GET /hubs/bots HTTP/1.1\r\nHost: localhost:%d\r\nUpgrade: websocket\r\n"
    "Connection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: %s\r\n"
    "Sec-WebSocket-Protocol: stellarr.bot.v1\r\nAuthorization: Bearer %s\r\n\r\n" % (port, key, token)
).encode())
head = b""
while not head.endswith(b"\r\n\r\n"):
    chunk = sock.recv(1)
    if not chunk:
        sys.exit("the gateway closed the upgrade: %r" % head)
    head += chunk
if b" 101 " not in head.split(b"\r\n")[0]:
    sys.exit("the gateway refused the upgrade: %r" % head)
if b"\r\nsec-websocket-protocol: stellarr.bot.v1\r\n" not in head.lower():
    sys.exit("the gateway did not select stellarr.bot.v1: %r" % head)

def read(n):
    data = b""
    while len(data) < n:
        chunk = sock.recv(n - len(data))
        if not chunk:
            raise EOFError
        data += chunk
    return data

def frame():
    first, second = read(2)
    length = second & 0x7F
    if length == 126:
        length = struct.unpack(">H", read(2))[0]
    elif length == 127:
        length = struct.unpack(">Q", read(8))[0]
    return first & 0x0F, read(length)

sock.settimeout(10)
opcode, payload = frame()
if opcode == 8:
    sys.exit("the gateway closed before ready: %r" % payload[:2].hex())
record = json.loads(payload)
if record.get("type") != "ready":
    sys.exit("the first frame must be ready: %r" % record)
print("READY", flush=True)
sock.settimeout(1)
deadline = time.time() + 3
while time.time() < deadline:
    try:
        opcode, payload = frame()
    except socket.timeout:
        continue
    if opcode == 8:
        sys.exit("the gateway closed an idle connection: %r" % payload[:2].hex())
print("OPEN", flush=True)
'

# A request from a sibling container, as a bot worker deployed beside the
# instance makes it: plain HTTP to the instance's name on port 80, from the
# image itself (bash's /dev/tcp, no curl or python in it). With a token it asks
# for the upgrade to stellarr.bot.v1; without one it is a plain request that
# closes the connection. Prints what the instance answered, text only, for
# three seconds at most.
#   sibling NETWORK PATH [TOKEN [HEADER [METHOD]]]
# shellcheck disable=SC2016 # the sibling's shell expands these
plain_script='
path=$1 token=$2 extra=$3 method=${4:-GET}
exec 3<>"/dev/tcp/'"$name"'/80"
request="$method $path HTTP/1.1\r\nHost: '"$name"'\r\n"
if [ -n "$token" ]; then
  request+="Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n"
  request+="Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: stellarr.bot.v1\r\n"
  request+="Authorization: Bearer $token\r\n"
else
  request+="Connection: close\r\n"
fi
[ -z "$extra" ] || request+="$extra\r\n"
printf "%b\r\n" "$request" >&3
timeout 3 cat <&3 | LC_ALL=C tr -c "[:print:]\r\n" "."
true'

sibling() {
  local network=$1 arguments=()
  shift
  # A Python that writes CRLF (on Windows) leaves a CR on a value read with field.
  for argument in "$@"; do arguments+=("${argument//$'\r'/}"); done
  set -- "${arguments[@]}"
  # MSYS_NO_PATHCONV: Git Bash on Windows would rewrite /hubs/bots as a file path.
  MSYS_NO_PATHCONV=1 docker run --rm --network "$network" --entrypoint bash "$image" -c "$plain_script" sibling "$@"
}

# The sibling's request must be answered with a 308 to https.
expect_plain_redirect() {
  local reply
  reply=$(sibling "$@") || fail "A sibling could not run: $reply"
  head -n 1 <<<"$reply" | grep -q ' 308 ' || fail "Plain $2 from a sibling was not redirected: $(head -c 300 <<<"$reply")"
  grep -qi '^location: https://' <<<"$reply" || fail "The redirect for plain $2 has no https location: $(head -c 300 <<<"$reply")"
}

# The sibling's upgrade must be taken: 101, stellarr.bot.v1 selected, and the
# first frame is `ready`.
expect_plain_gateway() {
  local reply
  reply=$(sibling "$@") || fail "A sibling could not run: $reply"
  head -n 1 <<<"$reply" | grep -q ' 101 ' || fail "Plain /hubs/bots from a sibling was not upgraded: $(head -c 300 <<<"$reply")"
  grep -qi '^sec-websocket-protocol: stellarr.bot.v1' <<<"$reply" || fail "The gateway did not select stellarr.bot.v1: $(head -c 300 <<<"$reply")"
  grep -q '"type":"ready"' <<<"$reply" || fail "The gateway sent no ready frame to the sibling: $(tail -c 300 <<<"$reply")"
}

# The sibling's read must reach the instance: it knows the token, and has no
# interaction of that id.
expect_plain_read() {
  local reply
  reply=$(sibling "$1" "$2" '' "Authorization: Bearer $3") || fail "A sibling could not run: $reply"
  head -n 1 <<<"$reply" | grep -q ' 404 ' || fail "Plain $2 from a sibling did not reach the instance: $(head -c 300 <<<"$reply")"
  grep -qi '^cache-control: no-store' <<<"$reply" || fail "The answer to $2 is not the instance's: $(head -c 300 <<<"$reply")"
}

# The upgrade for a bot's sound must reach the instance, which is asked for the
# gateway's subprotocol there and takes none but the sound's own.
expect_plain_sound() {
  local reply
  reply=$(sibling "$1" /hubs/bots/voice "$2") || fail "A sibling could not run: $reply"
  head -n 1 <<<"$reply" | grep -q ' 400 ' || fail "Plain /hubs/bots/voice from a sibling did not reach the instance: $(head -c 300 <<<"$reply")"
  grep -q 'stellarr.bot.voice.v1' <<<"$reply" || fail "The answer to /hubs/bots/voice is not the instance's: $(head -c 300 <<<"$reply")"
}

# Starts the instance; the arguments are more docker run options.
start_instance() {
  docker run -d --name "$name" -v "$volume:/data/stellarr" --network "$network" \
    -e STELLARR_DOMAIN=localhost -e "STELLARR_HTTPS_PORT=$port" \
    --health-interval 5s ${limits[@]+"${limits[@]}"} -p "127.0.0.1:$port:443" "$@" "$image" >/dev/null
}

step="starting $image as $name on port $port, on the network $network"
docker rm -f "$name" >/dev/null 2>&1 || true
docker volume rm "$volume" >/dev/null 2>&1 || true
docker network rm "$network" "$public_network" >/dev/null 2>&1 || true
docker network create "$network" >/dev/null
# 198.51.100.0/24 (TEST-NET-2) is not a private range: a peer in it is an
# outside address as far as the instance can tell.
docker network create --subnet 198.51.100.0/24 "$public_network" >/dev/null
start_instance
docker network connect "$public_network" "$name"
before=''
step="waiting for the container to be healthy"
wait_healthy "$before"

step="reading the setup code from the log"
code=''
for _ in $(seq 1 30); do
  code=$(docker logs "$name" 2>&1 | sed -n 's/.*Setup code: \([^ ]*\)\. Open.*/\1/p' | tail -n 1)
  [[ -z $code ]] || break
  sleep 1
done
[[ -n $code ]] || fail "The log shows no setup code."

step="founding the owner"
expect_status 201 POST /api/auth/register -H 'Content-Type: application/json' \
  -d "{\"username\":\"owner\",\"displayName\":\"Owner\",\"email\":\"owner@example.test\",\"password\":\"$password\",\"setupCode\":\"$code\"}"

step="signing in"
sign_in
expect_status 200 GET /api/bootstrap
channel=$(python3 -I -c '
import json, sys
channels = json.load(open(sys.argv[1]))["channels"]
print(next(c["id"] for c in channels if c["name"] == "general"))' "$work/body")
[[ -n $channel ]] || fail "The instance has no general channel."

step="posting a message and seeing it over the hub"
cookie=$(awk -F'\t' '$6 ~ /session/ { print $6 "=" $7; exit }' "$jar")
[[ -n $cookie ]] || fail "Signing in set no session cookie."
python3 -I -c "$listen_script" "$port" "$cookie" "smoke-before-backup" >"$work/hub" 2>"$work/hub-error" &
hub=$!
for _ in $(seq 1 30); do
  grep -q READY "$work/hub" && break
  kill -0 "$hub" 2>/dev/null || fail "The hub listener ended: $(cat "$work/hub-error")"
  sleep 1
done
grep -q READY "$work/hub" || fail "The hub listener never connected."
expect_status 201 POST "/api/channels/$channel/messages" -H 'Content-Type: application/json' \
  -d '{"content":"smoke-before-backup"}'
wait "$hub" || fail "The message did not arrive over the hub: $(cat "$work/hub-error")"
grep -q OK "$work/hub" || fail "The hub listener did not report the message."

step="uploading a file and downloading it back"
{ printf '%%PDF-1.4\n'; head -c 4096 /dev/urandom; } >"$work/upload.pdf"
expect_status 201 POST /api/uploads/images -F "file=@$work/upload.pdf;type=application/pdf;filename=smoke.pdf"
url=$(field url)
expect_status 200 GET "$url"
cmp -s "$work/upload.pdf" "$work/body" || fail "The downloaded file differs from the uploaded one."

step="posting through an incoming webhook, with the secret in the path"
expect_status 200 GET /api/cockpit/settings
python3 -I -c '
import json, sys
settings = json.load(open(sys.argv[1]))
keep = ["instanceName", "timeZone", "mailingEnabled", "mailFromAddress", "inviteMailEnabled", "recoveryMailEnabled",
        "alertMailEnabled", "backupRetentionDays", "logRetentionDays", "orphanObjectRetentionDays", "automaticCleanupEnabled"]
change = {key: settings[key] for key in keep}
# A production instance has mail on with no sender yet, which the form refuses to save: this one sends none.
for key in ["mailingEnabled", "inviteMailEnabled", "recoveryMailEnabled", "alertMailEnabled"]:
    change[key] = False
change["incomingWebhooksEnabled"] = True
print(json.dumps(change))' "$work/body" >"$work/settings.json"
expect_status 200 PUT /api/cockpit/settings -H 'Content-Type: application/json' -d "@$work/settings.json"
expect_status 201 POST /api/admin/webhooks -H 'Content-Type: application/json' \
  -d "{\"name\":\"Smoke\",\"channelId\":\"$channel\"}"
hook_path=$(python3 -I -c '
import json, sys, urllib.parse
print(urllib.parse.urlparse(json.load(open(sys.argv[1]))["url"]).path)' "$work/body")
secret=${hook_path##*/}
[[ $hook_path == /api/webhooks/*/* && -n $secret ]] || fail "The webhook's address is not /api/webhooks/<id>/<secret>: $hook_path"
status=$(curl -ksS -o "$work/body" -w '%{http_code}' -X POST -H 'Content-Type: application/json' \
  -d '{"content":"smoke-webhook"}' "$base$hook_path") || fail "The webhook could not be reached."
[[ $status == 204 ]] || fail "POST $base/api/webhooks/<id>/*** answered $status, not 204: $(head -c 400 "$work/body")"
expect_status 200 GET "/api/channels/$channel/messages"
grep -q 'smoke-webhook' "$work/body" || fail "The webhook's message is not in the channel."
grep -q '"kind":"webhook"' "$work/body" || fail "The webhook's message does not carry the webhook marker."

step="checking that the request log hides the webhook's secret"
requests=''
for _ in $(seq 1 10); do
  docker logs "$name" >"$work/log" 2>&1
  requests=$(grep -F 'POST /api/webhooks/' "$work/log" || true)
  [[ -z $requests ]] || break
  sleep 1
done
[[ -n $requests ]] || fail "The log has no line for the webhook's request."
grep -qF '/***' <<<"$requests" || fail "The log line for the webhook does not show ***: $requests"
docker logs "$name" >"$work/log" 2>&1
if grep -qF -e "$secret" "$work/log"; then
  fail "The container's log holds the webhook's secret."
fi

step="admitting a bot in Cockpit"
python3 -I -c '
import json
manifest = {
    "protocol": 1, "id": "smoke-dice", "version": "1.0.0", "name": "Smoke Dice",
    "description": "Rolls dice for the smoke test.",
    "author": {"name": "Smoke", "url": "https://smoke.example"},
    "permissions": ["commands.respond"],
    "commands": [{"name": "rzut", "description": "Roll dice.", "options": [
        {"name": "dice", "description": "Dice expression", "type": "string", "required": True}]}],
}
print(json.dumps({"manifest": json.dumps(manifest), "operator": {"name": "Smoke", "url": "https://smoke.example"}}))' >"$work/bot.json"
expect_status 201 POST /api/cockpit/bots -H 'Content-Type: application/json' -d "@$work/bot.json"
bot_token=$(field token)
[[ -n $bot_token ]] || fail "Admitting the bot answered no token."

step="opening /hubs/bots through nginx with the bot's token"
python3 -I -c "$bot_script" "$port" "$bot_token" >"$work/bot" 2>"$work/bot-error" \
  || fail "The bot's socket through nginx failed: $(cat "$work/bot-error")"
grep -q READY "$work/bot" || fail "The gateway sent no ready frame."
grep -q OPEN "$work/bot" || fail "The bot's socket did not stay open."

# A worker deployed beside the instance connects with instance "http://NAME"
# and allowPlaintext: plain port 80, from a private address on the network.
# Only the bot gateway, the connection of a bot's sound and what a bot reads
# while it answers are served that way; everything else is redirected.
step="opening /hubs/bots over plain HTTP from a sibling container"
expect_plain_gateway "$network" /hubs/bots "$bot_token"

step="the connection of a bot's sound over plain HTTP from a sibling container reaches the instance"
expect_plain_sound "$network" "$bot_token"

step="a bot's reads over plain HTTP from a sibling container reach the instance"
reads=/api/bot/interactions/00000000-0000-4000-8000-000000000001
expect_plain_read "$network" "$reads/messages" "$bot_token"
expect_plain_read "$network" "$reads/messages?limit=40&before=00000000-0000-4000-8000-000000000002" "$bot_token"
expect_plain_read "$network" "$reads/attachments/00000000-0000-4000-8000-000000000003?preview=1" "$bot_token"

step="plain HTTP from a sibling container is redirected everywhere else"
expect_plain_redirect "$network" /hubs/app "$bot_token"
expect_plain_redirect "$network" /hubs/bots/x "$bot_token"
expect_plain_redirect "$network" /hubs/botsx "$bot_token"
expect_plain_redirect "$network" '/hubs/bots?x=1' "$bot_token"
expect_plain_redirect "$network" /hubs/bots/ "$bot_token"
expect_plain_redirect "$network" /hubs/bots/voice/ "$bot_token"
expect_plain_redirect "$network" '/hubs/bots/voice?x=1' "$bot_token"
expect_plain_redirect "$network" "$reads" "$bot_token"
expect_plain_redirect "$network" "$reads/messages/" "$bot_token"
expect_plain_redirect "$network" "$reads/messages?before=%2e%2e" "$bot_token"
expect_plain_redirect "$network" "$reads/../../../channels/messages" "$bot_token"
expect_plain_redirect "$network" /api/health "$bot_token"
expect_plain_redirect "$network" "$hook_path" '' '' POST
expect_plain_redirect "$network" /

step="plain HTTP from an address that is not private is redirected, even for a bot"
expect_plain_redirect "$public_network" /hubs/bots "$bot_token"
expect_plain_redirect "$public_network" /hubs/bots/voice "$bot_token"
expect_plain_redirect "$public_network" "$reads/messages" "$bot_token"

# A peer listed in STELLARR_TRUSTED_PROXIES is a proxy, not a worker: the
# same instance and data, started again with the network's subnet listed,
# redirects a plain /hubs/bots unless the peer says it forwards HTTPS. The
# instance keeps that setting for the steps below.
step="restarting with the network's subnet as a trusted proxy"
subnet=$(docker network inspect -f '{{(index .IPAM.Config 0).Subnet}}' "$network")
[[ -n $subnet ]] || fail "The network $network has no subnet."
docker stop -t 75 "$name" >/dev/null
docker rm "$name" >/dev/null
before=''
start_instance -e "STELLARR_TRUSTED_PROXIES=$subnet"
wait_healthy "$before"
step="a trusted proxy's plain /hubs/bots is redirected, unless it forwards https"
expect_plain_redirect "$network" /hubs/bots "$bot_token"
expect_plain_redirect "$network" /hubs/bots/voice "$bot_token"
expect_plain_redirect "$network" "$reads/messages" "$bot_token"
expect_plain_gateway "$network" /hubs/bots "$bot_token" 'X-Forwarded-Proto: https'

step="the first connection paired the bot"
expect_status 200 GET /api/cockpit/bots
python3 -I -c '
import json, sys
bot = json.load(open(sys.argv[1]))["bots"][0]
sys.exit(0 if bot["paired"] else "the bot is not paired: %r" % bot)' "$work/body" || fail "The first connection did not pair the bot."

step="making a full backup"
expect_status 202 POST /api/cockpit/backups -H 'Content-Type: application/json' \
  -d '{"database":true,"objects":true,"keys":true,"instance":true}'
archive=$(field id)
settled=''
for _ in $(seq 1 60); do
  expect_status 200 GET /api/cockpit/backups
  if grep -q "\"id\":\"$archive\"" "$work/body" && [[ $(field job) == None ]]; then
    settled=yes
    break
  fi
  sleep 1
done
[[ -n $settled ]] || fail "The backup $archive did not finish."

step="posting a message after the backup"
expect_status 201 POST "/api/channels/$channel/messages" -H 'Content-Type: application/json' \
  -d '{"content":"smoke-after-backup"}'

step="staging the restore with the operator's tool"
docker exec "$name" stellarr backup restore "$archive" --yes
before=$(started_at)
step="restarting, which applies the staged backup"
docker restart -t 75 "$name" >/dev/null
wait_healthy "$before"

step="signing in again after the restore"
sign_in
expect_status 200 GET "/api/channels/$channel/messages"
grep -q 'smoke-before-backup' "$work/body" || fail "The message from before the backup is gone."
if grep -q 'smoke-after-backup' "$work/body"; then
  fail "The message written after the backup is still there: the restore changed nothing."
fi
expect_status 200 GET "$url"
cmp -s "$work/upload.pdf" "$work/body" || fail "The restored file differs from the uploaded one."

step="stellarr status"
docker exec "$name" stellarr status

step="measuring the memory"
echo "=== MEMORY (limits: ${STELLARR_SMOKE_LIMITS:-none}) ==="
for file in memory.peak memory.current memory.max; do
  value=$(docker exec "$name" cat "/sys/fs/cgroup/$file" 2>/dev/null || echo unavailable)
  if [[ $value =~ ^[0-9]+$ ]]; then
    echo "$file: $((value / 1048576)) MiB"
  else
    echo "$file: $value"
  fi
done
docker stats --no-stream --format 'docker stats: {{.MemUsage}} ({{.MemPerc}}), cpu {{.CPUPerc}}' "$name" || true
echo "resident memory by process (KiB):"
docker exec "$name" sh -c '
  for status in /proc/[0-9]*/status; do
    awk "/^Name:/ { name = \$2 } /^VmRSS:/ { rss = \$2 } END { if (rss != \"\") printf \"%10d  %s\\n\", rss, name }" "$status" 2>/dev/null
  done | sort -rn' || true
echo "=== END MEMORY ==="

step=''
echo "PASS: the image founded an owner, carried a message over the hub, kept a file, took a webhook and a bot worker through nginx, served the bot gateway over plain HTTP to a sibling container only, and came back from a backup."
