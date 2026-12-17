import { useCallback, useState, type SyntheticEvent } from "react";

/**
 * Which stream the tile's `<video>` has shown a frame of, learnt from the
 * element itself. A picture the media server holds back keeps its last frame
 * on screen, but only a picture that has one: before its first frame a held
 * one would be a black tile, so its tile says why there is no picture instead.
 *
 * `given` is the stream the tile has now. A stream that leaves the tile takes
 * its frame along: the element goes with it, so the same stream given again
 * plays on a new element that has shown nothing yet. `onShown` hears of each
 * first frame, for a caller that lays the tile out by it.
 */
export function useShownStream(given: MediaStream | null, onShown?: (stream: MediaStream) => void) {
  const [shown, setShown] = useState<MediaStream | null>(null);
  if (shown !== null && shown !== given) setShown(null);
  const onLoadedData = useCallback(
    (event: SyntheticEvent<HTMLVideoElement>) => {
      const stream = event.currentTarget.srcObject as MediaStream | null;
      setShown(stream);
      if (stream) onShown?.(stream);
    },
    [onShown],
  );
  return { shown: shown === given ? shown : null, onLoadedData };
}
