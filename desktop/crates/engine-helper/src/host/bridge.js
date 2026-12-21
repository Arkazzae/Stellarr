// This page's one way out: a request that the helper answers itself or hands
// to the app. An answer that is not ok is thrown with its status and code.
export async function bridge(message, signal) {
  const response = await fetch("/_stellarr/host/bridge", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(message),
    signal,
  });
  const value = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw Object.assign(new Error(typeof value.error === "string" ? value.error : "Activity request failed."),
      { status: Number(value.status) || 0, ...(typeof value.code === "string" ? { code: value.code } : {}) });
  }
  return value;
}
