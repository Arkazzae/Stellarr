/** The Cache Storage cache that holds every activity's kept files. */
export const ASSET_STORE: string;
export const assetStore: { generation: number; downloads: Set<AbortController> };
/** Deletes every kept file of every activity (sign-out, another account). Never throws. */
export function wipeAssetStore(storage?: CacheStorage): Promise<void>;
