import { locales } from "@/i18n";
import { useEffect, useId, useMemo, useState, useSyncExternalStore } from "react";

import { Button } from "@stellarr/ui";
import { Icon, type IconName } from "@stellarr/icons";
import { Modal } from "@/components/primitives/Modal";
import { DialogHeader } from "@/components/settings/DialogHeader";
import type { MessageKey } from "@/i18n";
import { desktopPackageUrl, ownDesktopPackage, type DesktopPackage } from "@/lib/platform/desktopPackages";
import type { ClientRelease } from "@/lib/platform/desktopRelease";
import { installationMode, promptInstallation, subscribeInstallation } from "@/lib/platform/install";
import { formatBytes } from "@/lib/format/format";
import { safeAssetUrl } from "@/lib/format/safeUrl";
import { useLanguage } from "@/state/hooks";

export interface ClientDownloadModalProps {
  open: boolean;
  onClose(): void;
  onNotifications?: () => void;
  loadReleases(signal?: AbortSignal): Promise<ClientRelease[]>;
}

type Releases =
  | { status: "loading" }
  | { status: "failed" }
  | { status: "loaded"; releases: ClientRelease[] };

/** What each published platform is called, and the mark it carries. */
const PLATFORM: Record<ClientRelease["platform"], { icon: IconName; name: string }> = {
  android: { icon: "mobile", name: "Android" },
  arch: { icon: "cpu", name: "Arch Linux" },
};

function ReleaseOption({
  release,
  published,
}: {
  release: ClientRelease;
  published: Intl.DateTimeFormat;
}) {
  const { t } = useLanguage();
  const platform = PLATFORM[release.platform];
  const downloadUrl = safeAssetUrl(release.downloadUrl);

  return (
    <article className="client-option">
      <span className="client-option-ico" aria-hidden="true">
        <Icon name={platform.icon} size={20} />
      </span>
      <div className="client-option-text">
        <b>{platform.name}</b>
        <span>
          {release.architecture} ·{" "}
          {t("desktopRelease.meta", {
            size: formatBytes(release.sizeBytes),
            date: published.format(new Date(release.publishedAt)),
          })}
        </span>
        <small>{t("desktopRelease.version", { version: release.version })}</small>
        <small className="client-option-checksum">
          SHA-256 · <code title={release.sha256}>{release.sha256}</code>
        </small>
      </div>
      {downloadUrl !== undefined && <Button asChild variant="primary" size="sm">
        <a href={downloadUrl} download={release.fileName}>
          <Icon name="download" size={15} />
          {t("client.download")}
        </a>
      </Button>}
    </article>
  );
}

/** The desktop app's packages by system, as the project's site offers them. */
const SYSTEMS: readonly {
  name: string;
  needs: MessageKey;
  packages: readonly { name: DesktopPackage; label: MessageKey }[];
}[] = [
  {
    name: "Windows",
    needs: "client.windowsNeeds",
    packages: [
      { name: "windows", label: "client.installer" },
      { name: "windows-portable", label: "client.portable" },
    ],
  },
  { name: "macOS", needs: "client.macosNeeds", packages: [{ name: "macos", label: "client.diskImage" }] },
  {
    name: "Linux",
    needs: "client.linuxNeeds",
    packages: [
      { name: "deb", label: "client.deb" },
      { name: "rpm", label: "client.rpm" },
      { name: "arch", label: "client.arch" },
      { name: "appimage", label: "client.appimage" },
    ],
  },
];

/** In a tab of its own, so a call on this page goes on whatever the project's site answers. */
const downloadLink = (name: DesktopPackage) =>
  ({ href: desktopPackageUrl(name), target: "_blank", rel: "noopener noreferrer" }) as const;

/** The desktop app: this computer's package first, the others in one quiet list below it. */
function DesktopPackages() {
  const { t } = useLanguage();
  const [own] = useState(() => ownDesktopPackage());

  return (
    <>
      {SYSTEMS.flatMap(({ name: system, needs, packages }) =>
        packages.filter(({ name }) => name === own).map(({ name, label }) => (
          <article key={name} className="client-option">
            <img src="/pwa/icon-192.png" width="44" height="44" alt="" />
            <div className="client-option-text">
              <b>{t("client.desktopFor", { system })}</b>
              <span>{t(needs)}</span>
              <small>{t(label)}</small>
            </div>
            <Button asChild size="sm">
              <a {...downloadLink(name)}>
                <Icon name="download" size={15} />
                {t("client.download")}
              </a>
            </Button>
          </article>
        )),
      )}
      <article className="client-option client-packages">
        {SYSTEMS.map(({ name: system, needs, packages }) => {
          const others = packages.filter(({ name }) => name !== own);
          return others.length > 0 && (
            <div key={system}>
              <b>{system}</b>
              <small>{t(needs)}</small>
              <span>
                {others.map(({ name, label }) => (
                  <a key={name} {...downloadLink(name)}>{t(label)}</a>
                ))}
              </span>
            </div>
          );
        })}
      </article>
    </>
  );
}

/**
 * Which client to install, raised from the launcher at the foot of the rail
 * beside the other things that are about the app rather than about one server:
 * the desktop app on a computer, this page as an app on a phone or tablet.
 *
 * Never opened by the desktop client: it is the download.
 */
export function ClientDownloadModal({ open, onClose, loadReleases, onNotifications }: ClientDownloadModalProps) {
  const { locale, t } = useLanguage();
  const titleId = useId();
  const mode = useSyncExternalStore(subscribeInstallation, installationMode);
  const [promptFailed, setPromptFailed] = useState(false);
  // Only written from the request's own callbacks, so opening the dialog again
  // shows the last answer while the next one is fetched instead of blanking.
  const [state, setState] = useState<Releases>({ status: "loading" });

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    loadReleases(controller.signal).then(
      (releases) => setState({ status: "loaded", releases }),
      (error: unknown) => {
        if (!(error instanceof DOMException && error.name === "AbortError")) {
          setState({ status: "failed" });
        }
      },
    );
    return () => controller.abort();
  }, [open, loadReleases]);

  const published = useMemo(
    () =>
      new Intl.DateTimeFormat(locale === "en" ? "en-US" : locales[locale].tag, {
        dateStyle: "long",
      }),
    [locale],
  );
  const releases = state.status === "loaded" ? state.releases : [];

  return (
    <Modal
      open={open}
      onClose={onClose}
      labelledBy={titleId}
      className="act-modal client-modal"
      exitMs={200}
    >
      <div className="am-card">
        <DialogHeader
          titleId={titleId}
          title={t("client.title")}
          detail={t("client.subtitle")}
          onClose={onClose}
          centered
        />

        <div className="dlg-body client-list">
          {mode === "computer" ? <DesktopPackages /> : <article className="client-option">
            <img src="/pwa/icon-192.png" width="44" height="44" alt="" />
            <div className="client-option-text">
              <b>{mode === "installed" ? t("pwa.installed") : "Stellarr"}</b>
              <span>{t(mode === "installed" ? "pwa.current" : promptFailed ? "pwa.menu" : `pwa.${mode}`)}</span>
            </div>
            {mode === "prompt" && (
              <Button size="sm" onClick={() => {
                setPromptFailed(false);
                void promptInstallation().catch(() => setPromptFailed(true));
              }}>{t("pwa.install")}</Button>
            )}
            {mode === "installed" && onNotifications && (
              <Button size="sm" onClick={onNotifications}>{t("pwa.notifications")}</Button>
            )}
          </article>}
          {/* What the administrator published on this instance. On a computer
              it only adds to the packages above, so its absence says nothing. */}
          {releases.length > 0 ? (
            releases.map((release) => (
              <ReleaseOption key={release.platform} release={release} published={published} />
            ))
          ) : mode === "computer" ? null : state.status === "loading" ? (
            <p className="desktop-release-state" role="status">
              {t("desktopRelease.loading")}
            </p>
          ) : state.status === "failed" ? (
            <p className="desktop-release-state bad" role="alert">
              {t("desktopRelease.failed")}
            </p>
          ) : (
            <p className="desktop-release-state">{t("client.empty")}</p>
          )}

          {/* The browser stays in the same list so the dialog answers both
              questions at once: what can be installed and what is running. */}
          {mode !== "installed" && <article className="client-option current">
            <span className="client-option-ico" aria-hidden="true">
              <Icon name="globe" size={20} />
            </span>
            <div className="client-option-text">
              <b>{t("client.web")}</b>
              <span>{t("client.webDetail")}</span>
            </div>
            <span className="client-option-tag">{t("client.inUse")}</span>
          </article>}

          {releases.some((release) => release.platform === "android") ? (
            <p className="set-note">{t("client.androidInstall")}</p>
          ) : null}
        </div>
      </div>
    </Modal>
  );
}
