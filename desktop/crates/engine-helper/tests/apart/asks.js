const said = ask => ask.then(r => r.status, e => e.name);
/** One of the package's files. */
export const data = () => said(fetch("data.json"));
/** The host page's bridge, which answers nobody else, wherever it is asked for. */
export const bridge = () => said(fetch("/_stellarr/host/bridge", {
  method: "POST",
  headers: { "content-type": "application/json" },
  body: '{"kind":"probe-bridge"}',
}));
