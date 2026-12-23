import { bridge, data } from "./asks.js";

onconnect = async ({ ports: [port] }) => port.postMessage([await data(), await bridge()]);
