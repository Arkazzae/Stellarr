import { useEffect, useState } from "react";

import { useGifConfig } from "@/hooks/useGifConfig";
import { useMediaQuery } from "@/hooks/useMediaQuery";
import { customGifMediaUrl, fetchCustomGif, type CustomGif } from "@/lib/gifs/custom";
import { useLanguage } from "@/state/LanguageProvider";

import type { GalleryImage, GifPart } from "@/lib/messages/parts";

export interface CustomGifAttachmentProps {
  part: GifPart;
  onOpen?(images: GalleryImage[], index: number): void;
}

/** What was learned about one GIF id; `gif` is null when it could not be had. */
interface Outcome {
  id: string;
  gif: CustomGif | null;
}

const REL = "ugc nofollow noopener noreferrer";

/** The host of the page, for a provider whose name is not at hand. */
function hostOf(pageUrl: string): string {
  try {
    return new URL(pageUrl).hostname;
  } catch {
    return pageUrl;
  }
}

/**
 * A GIF from the instance's custom provider. The browser asks only its own
 * instance, which fetches the GIF from the provider: the size first, then the
 * picture as a plain image on this origin.
 *
 * A reader who asked for reduced motion sees the GIF's still frame when the
 * instance says it has one. Should the still fail to load all the same, the
 * animated GIF takes its place rather than a broken image. When the GIF cannot
 * be had at all, the message is a link to its page.
 */
export function CustomGifAttachment({ part, onOpen }: CustomGifAttachmentProps) {
  const { t } = useLanguage();
  const config = useGifConfig();
  const name = config?.provider === "custom" ? config.custom.name : hostOf(part.pageUrl);
  const reduceMotion = useMediaQuery("(prefers-reduced-motion: reduce)", true);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  // The GIF whose still frame failed to load.
  const [withoutStill, setWithoutStill] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    fetchCustomGif(part.id, controller.signal)
      .then((gif) => setOutcome({ id: part.id, gif }))
      .catch(() => {
        if (!controller.signal.aborted) setOutcome({ id: part.id, gif: null });
      });
    return () => controller.abort();
  }, [part.id]);

  // An outcome for a previous id says nothing about this one.
  const current = outcome?.id === part.id ? outcome : null;

  if (current !== null && current.gif === null) {
    return (
      <div className="att att-giphy-fallback">
        <span>{t("attachment.gifUnavailable")}</span>
        <a href={part.pageUrl} target="_blank" rel={REL}>
          {t("attachment.openGifIn", { name })}
        </a>
      </div>
    );
  }

  if (current === null || current.gif === null) {
    // The size is the instance's to tell, so the box is a guess until it
    // answers; the caption line is held too, so nothing moves when it does.
    return (
      <div className="att att-giphy" role="status">
        <div className="att-giphy-loading" />
        <div className="att-giphy-caption" aria-hidden="true">
          {" "}
        </div>
        <span className="sr-only">{t("attachment.loadingGifFrom", { name })}</span>
      </div>
    );
  }

  const { gif } = current;
  const alt = gif.alt ?? t("gif.untitledFrom", { name });
  const full = customGifMediaUrl(gif.id, "full");
  const still = reduceMotion && gif.hasStill && withoutStill !== gif.id;
  const media = (
    <img
      // A new element for the other rendition, so a failure of one is not taken for the other.
      key={still ? "still" : "full"}
      src={still ? customGifMediaUrl(gif.id, "still") : full}
      alt={alt}
      width={gif.width}
      height={gif.height}
      loading="lazy"
      onError={() => {
        if (still) setWithoutStill(gif.id);
        else setOutcome({ id: gif.id, gif: null });
      }}
    />
  );

  return (
    <figure className="att att-giphy">
      {onOpen === undefined ? (
        media
      ) : (
        <button
          type="button"
          className="att-giphy-media"
          aria-label={t("attachment.zoomGif", { alt })}
          onClick={() => onOpen([{ src: full, alt }], 0)}
        >
          {media}
        </button>
      )}
      <figcaption>
        <a href={part.pageUrl} target="_blank" rel={REL}>
          {name}
        </a>
      </figcaption>
    </figure>
  );
}
