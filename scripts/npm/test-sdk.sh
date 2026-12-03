#!/usr/bin/env bash
# Test the same tarball that will be published, outside the monorepo.
set -euo pipefail
archive=$(realpath "${1:?SDK tarball}")
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
printf '%s\n' '{"name":"sdk-consumer","private":true}' > package.json
npm install --offline --ignore-scripts --no-audit --no-fund "$archive"
node --input-type=module -e 'import {connect} from "@stellarr/sdk"; if (typeof connect !== "function") process.exit(1)'
mkdir activity
printf '%s\n' '{"id":"poll","protocol":1,"version":"1.0.0","name":"Poll","description":"SDK smoke test","icon":"icon.png"}' > activity/stellarr.json
printf '%s\n' '<title>Poll</title>' > activity/index.html
node -e 'require("node:fs").writeFileSync("activity/icon.png",Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aKioAAAAASUVORK5CYII=","base64"))'
node_modules/.bin/stellarr validate --dir activity
node_modules/.bin/stellarr pack --dir activity --out release
test -s release/stellarr-release.json
mkdir bot
printf '%s\n' '{"protocol":1,"id":"dice","version":"1.0.0","name":"Dice","description":"Roll dice in a selected channel.","author":{"name":"Dice Club","url":"https://dice.example"},"permissions":["commands.respond"],"commands":[{"name":"rzut","description":"Roll dice, for example 2d6.","options":[{"name":"dice","description":"Dice expression","type":"string","required":true}]}]}' > bot/stellarr.bot.json
test "$(node_modules/.bin/stellarr bot validate bot/stellarr.bot.json)" = "dice 1.0.0 · 1 command"
node --input-type=module -e 'import {connectBot, decline} from "@stellarr/sdk/bots"; if (typeof connectBot !== "function" || typeof decline !== "function") process.exit(1)'
