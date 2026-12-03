import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

/** Whose card is open, and the element it hangs off. */
interface OpenProfileState {
  userId: string;
  anchor: HTMLElement;
  /**
   * Keyboard and precise-pointer openings move focus into the card. A touch
   * opening leaves it on the trigger, so the message field stays quiet.
   */
  autoFocus: boolean;
}

/**
 * The card of a webhook or a bot, which is not a person and has no profile.
 * It is kept apart from the person's card so that opening it asks nothing of
 * the members, friends or roles that card is made from.
 */
interface OpenIntegrationState {
  /** The author row of the webhook or the installation. */
  authorId: string;
  /** What the message said of it, which the card shows before and without the server's answer. */
  kind: "webhook" | "bot";
  name: string;
  anchor: HTMLElement;
  autoFocus: boolean;
}

export interface ProfileValue {
  /** The open card, or null when there is none. */
  open: OpenProfileState | null;
  /** The open card of a webhook or a bot, or null. Never open together with `open`. */
  integration: OpenIntegrationState | null;
  /**
   * Opens the card for `userId` beside `anchor`. Activating the same control
   * again closes it, as any control that opens a panel must. With
   * `integration`, `userId` is a webhook's or a bot's author row and the card
   * that opens is theirs.
   */
  toggle: (
    userId: string,
    anchor: HTMLElement,
    integration?: { kind: "webhook" | "bot"; name: string },
  ) => void;
  close: () => void;
}

const ProfileContext = createContext<ProfileValue | null>(null);

/**
 * Which person's mini profile is on screen.
 *
 * There is one card for the whole app rather than one per row: a roster row, an
 * avatar in the transcript and a friend all open the same card, no two can be
 * open at once, and the card has to escape the `overflow: hidden` of whichever
 * list raised it.
 *
 * The anchor is the element and not its rectangle, so the card can follow it
 * while the page scrolls and close itself when the element goes away, which
 * happens routinely because the transcript recycles its rows.
 */
export function ProfileProvider({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState<OpenProfileState | null>(null);
  const [integration, setIntegration] = useState<OpenIntegrationState | null>(null);
  // A click does not say how it was made, so the last pointer or key event
  // before it decides whether it was a touch.
  const lastInputWasTouch = useRef(false);

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      lastInputWasTouch.current = event.pointerType === "touch" || event.pointerType === "pen";
    };
    const onKeyDown = () => {
      lastInputWasTouch.current = false;
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown, true);
    };
  }, []);

  const toggle = useCallback<ProfileValue["toggle"]>((userId, anchor, integration) => {
    // A focused trigger is a keyboard user even if the last pointer event was a touch.
    const autoFocus = !lastInputWasTouch.current || anchor.matches(":focus-visible");
    if (integration !== undefined) {
      setOpen(null);
      setIntegration((current) =>
        current?.anchor === anchor
          ? null
          : { authorId: userId, kind: integration.kind, name: integration.name, anchor, autoFocus },
      );
      return;
    }
    setIntegration(null);
    setOpen((current) => (current?.anchor === anchor ? null : { userId, anchor, autoFocus }));
  }, []);

  const close = useCallback(() => {
    setOpen(null);
    setIntegration(null);
  }, []);

  const value = useMemo<ProfileValue>(
    () => ({ open, integration, toggle, close }),
    [open, integration, toggle, close],
  );

  return <ProfileContext.Provider value={value}>{children}</ProfileContext.Provider>;
}

export function useProfileContext(): ProfileValue {
  const value = useContext(ProfileContext);
  if (value === null) {
    throw new Error("useProfile must be used inside <ProfileProvider>");
  }
  return value;
}
