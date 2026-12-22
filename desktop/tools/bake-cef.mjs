// Generates the activity helper's bindings to CEF's C API from the pinned
// headers (packaging/engine/cef.json) and writes them next to the helper:
//   crates/engine-helper/src/cef/linux.rs, macos.rs and windows.rs
//
//   node tools/bake-cef.mjs --linux <cef dir> --macos <cef dir> --windows <cef dir> [--check]
//
// Each <cef dir> is an unpacked CEF binary distribution of the pinned version
// for that platform (only its include/ is read). The bindgen command line
// tool must be on PATH or named by BINDGEN, at the version below, with
// libclang. --check generates the files again and fails when one differs
// from the committed one; it needs the same headers and tools, so it runs on a
// build machine, not in the workspace checks.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const BINDGEN_VERSION = '0.72.1';
const pin = JSON.parse(readFileSync(new URL('../packaging/engine/cef.json', import.meta.url), 'utf8'));
const out = fileURLToPath(new URL('../crates/engine-helper/src/cef/', import.meta.url));

// What the helper calls. Every type these reach is generated with them.
const headers = [
  'include/cef_api_hash.h',
  'include/cef_version_info.h',
  'include/capi/cef_app_capi.h',
  'include/capi/cef_audio_handler_capi.h',
  'include/capi/cef_browser_capi.h',
  'include/capi/cef_browser_process_handler_capi.h',
  'include/capi/cef_client_capi.h',
  'include/capi/cef_context_menu_handler_capi.h',
  'include/capi/cef_dialog_handler_capi.h',
  'include/capi/cef_display_handler_capi.h',
  'include/capi/cef_download_handler_capi.h',
  'include/capi/cef_drag_handler_capi.h',
  'include/capi/cef_focus_handler_capi.h',
  'include/capi/cef_jsdialog_handler_capi.h',
  'include/capi/cef_keyboard_handler_capi.h',
  'include/capi/cef_life_span_handler_capi.h',
  'include/capi/cef_load_handler_capi.h',
  'include/capi/cef_permission_handler_capi.h',
  'include/capi/cef_render_handler_capi.h',
  'include/capi/cef_request_context_capi.h',
  'include/capi/cef_request_handler_capi.h',
  'include/capi/cef_resource_handler_capi.h',
  'include/capi/cef_resource_request_handler_capi.h',
  'include/capi/cef_task_capi.h',
];
const functions = [
  'cef_api_hash', 'cef_api_version', 'cef_version_info',
  'cef_execute_process', 'cef_initialize', 'cef_shutdown',
  'cef_run_message_loop', 'cef_quit_message_loop',
  'cef_browser_host_create_browser', 'cef_request_context_create_context',
  'cef_post_task', 'cef_post_delayed_task', 'cef_currently_on',
  'cef_string_utf8_to_utf16', 'cef_string_utf16_to_utf8',
  'cef_string_utf16_clear', 'cef_string_utf8_clear', 'cef_string_userfree_utf16_free',
  'cef_string_multimap_alloc', 'cef_string_multimap_append', 'cef_string_multimap_free',
  'cef_string_multimap_size', 'cef_string_multimap_key', 'cef_string_multimap_value',
];

// Each platform's name in the pin and the target its headers are read for.
// Linux's come with the C library's own headers. Without the Windows and the
// macOS SDK, the stubs stand in for the few names the CEF headers use, with
// the layout they have on that system.
const platforms = {
  linux: { pinned: 'linux64', clang: ['--target=x86_64-unknown-linux-gnu'] },
  macos: {
    pinned: 'macosarm64',
    clang: ['--target=arm64-apple-macosx', '-ffreestanding', '-nostdlibinc'],
    stubs: {
      'TargetConditionals.h': '#pragma once\n',
      'string.h': '#pragma once\n#include <stddef.h>\n',
      'time.h': '#pragma once\ntypedef long time_t;\n',
    },
  },
  windows: {
    pinned: 'windows64',
    clang: ['--target=x86_64-pc-windows-msvc', '-ffreestanding'],
    stubs: {
      'windows.h': `#pragma once
typedef void* HANDLE; typedef struct HWND__* HWND; typedef struct HINSTANCE__* HINSTANCE;
typedef struct HICON__* HCURSOR; typedef struct HMENU__* HMENU; typedef unsigned long DWORD;
typedef wchar_t* LPWSTR; typedef struct tagMSG MSG; typedef struct tagRECT { long left, top, right, bottom; } RECT;
#define APIENTRY __stdcall
`,
      'string.h': '#pragma once\n#include <stddef.h>\n',
      'time.h': '#pragma once\ntypedef long long time_t;\n',
      'uchar.h': '#pragma once\ntypedef unsigned short char16_t;\n',
    },
  },
};

function argument(name) {
  const at = process.argv.indexOf(name);
  return at < 0 ? undefined : process.argv[at + 1];
}

function bindgen() {
  const tool = process.env.BINDGEN || 'bindgen';
  let version;
  try {
    version = execFileSync(tool, ['--version'], { encoding: 'utf8' }).trim();
  } catch {
    throw new Error(`bindgen ${BINDGEN_VERSION} is needed: cargo install bindgen-cli --version ${BINDGEN_VERSION} --locked`);
  }
  if (version !== `bindgen ${BINDGEN_VERSION}`) throw new Error(`Expected bindgen ${BINDGEN_VERSION}, found: ${version}`);
  return tool;
}

function generate(tool, platform, root) {
  const version = readFileSync(join(root, 'include/cef_version.h'), 'utf8').match(/#define CEF_VERSION "([^"]+)"/)?.[1];
  if (version !== pin.version) throw new Error(`${root} holds CEF ${version}, the pin is ${pin.version}`);
  const scratch = mkdtempSync(join(tmpdir(), 'bake-cef-'));
  try {
    const wrapper = join(scratch, 'wrapper.h');
    writeFileSync(wrapper, headers.map(h => `#include "${h}"\n`).join(''));
    const clang = ['-x', 'c', `-I${root}`, `-DCEF_API_VERSION=${pin.apiVersion}`];
    const { pinned, clang: target, stubs = {} } = platforms[platform];
    for (const [name, text] of Object.entries(stubs)) writeFileSync(join(scratch, name), text);
    clang.push(...target, `-I${scratch}`);
    const args = [
      wrapper,
      '--rust-edition', '2024', '--rust-target', '1.85',
      '--default-enum-style', 'consts',
      '--no-layout-tests', '--no-doc-comments', '--no-prepend-enum-name',
      '--allowlist-type', '_?cef_.*',
      '--dynamic-loading', 'Library', '--dynamic-link-require-all',
      ...functions.flatMap(f => ['--allowlist-function', f]),
      '--', ...clang,
    ];
    const code = execFileSync(tool, args, { encoding: 'utf8', maxBuffer: 64 << 20 });
    const hash = pin.apiHash[pinned];
    const head = `// Generated by desktop/tools/bake-cef.mjs from CEF ${pin.version}\n` +
      `// (${platform}, API ${pin.apiVersion}, hash ${hash}) with bindgen ${BINDGEN_VERSION}. Do not edit.\n\n` +
      `pub const API_VERSION: i32 = ${pin.apiVersion};\npub const API_HASH: &str = "${hash}";\n` +
      `pub const CEF_VERSION: &str = "${pin.version}";\n\n`;
    const file = join(scratch, `${platform}.rs`);
    writeFileSync(file, head + code);
    execFileSync('rustfmt', ['--edition', '2024', file]);
    return readFileSync(file, 'utf8');
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

const roots = {};
for (const platform of Object.keys(platforms)) {
  const root = argument(`--${platform}`) ?? process.env[`STELLARR_CEF_${platform.toUpperCase()}`];
  if (!root || !existsSync(join(root, 'include/cef_version.h')))
    throw new Error(`Pass --${platform} <unpacked CEF ${pin.version} ${platform} distribution>`);
  roots[platform] = root;
}
const tool = bindgen();
const stale = [];
for (const [platform, root] of Object.entries(roots)) {
  const result = generate(tool, platform, root);
  const target = join(out, `${platform}.rs`);
  if (process.argv.includes('--check')) {
    if (!existsSync(target) || readFileSync(target, 'utf8') !== result) stale.push(target);
  } else {
    writeFileSync(target, result);
  }
}
if (stale.length) throw new Error(`Re-run desktop/tools/bake-cef.mjs: ${stale.join(', ')} differ`);
