import { bridge, data } from "./asks.js";

postMessage([await data(), await bridge()]);
