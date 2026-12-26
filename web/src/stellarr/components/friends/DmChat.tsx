import { useMemo, type ReactNode } from "react";

import { Icon, type IconName } from "@stellarr/icons";
import { Avatar } from "@/components/primitives/Avatar";
import type { MessageTranslationOptions } from "@/components/room/attachments/TranslatedTextAttachment";
import { Composer, type ComposerScheduling } from "@/components/room/composer/Composer";
import type { ComposerChip } from "@/components/room/composer/ComposerChips";
import type { MessageGroupVM, TranscriptNotice } from "@/components/room/transcript/MessageGroup";
import { Transcript, type TranscriptSectionVM } from "@/components/room/transcript/Transcript";
import type { OpenProfile, PersonVM } from "@/components/view-models";
import { translateForDocument } from "@/i18n/defaultLocale";
import type { AttachmentCallbacks } from "@/lib/messages/parts";
import type { CustomEmoji } from "@/ports";

export interface DmChatProps {
  draftScope?: string;
  restoringFiles?: boolean;
  peer: PersonVM;
  /** Without the "@"; the intro prints it under the name. A bot's is its slug. */
  username: string;
  sections: TranscriptSectionVM[];
  onSend: (text: string) => Promise<void>;
  hasOlderMessages?: boolean;
  loadingOlderMessages?: boolean;
  onLoadOlderMessages?: () => void;
  chips: ComposerChip[];
  onAttach: (files: File[]) => void;
  onRemoveChip: (chipId: string) => void;
  onRetryChip: (chipId: string) => void;
  onReorderChips: (from: number, to: number) => void;
  /** From an author in the transcript. */
  onOpenProfile: OpenProfile;
  /** The server's own emoji: the picker and the reaction bar both offer them. */
  customEmoji?: readonly CustomEmoji[];
  translation?: MessageTranslationOptions;
  /** The same picture, clip and recording actions the channel transcript uses. */
  attachments?: AttachmentCallbacks;
  /** One action under the intro's sentence. */
  introAction?: ReactNode;
  /** The intro's sentence, when it has more to say than the plain one. */
  introText?: ReactNode;
  /** Draws the entries that are not messages (encryption lines, sealed history). */
  renderNotice?(notice: TranscriptNotice, group: MessageGroupVM): ReactNode;
  /** Writing is not possible here, and this says why; the composer gives way to it. */
  composerBlocked?: ReactNode;
  /** What stands before that reason; the lock of an encrypted conversation unless something else blocks it. */
  composerBlockedIcon?: IconName;
  /** Who is writing, above the composer, where the conversation shows it. */
  typing?: ReactNode;
  /** Sending later, where the conversation can hold a scheduled message. */
  scheduling?: ComposerScheduling;
}

/**
 * The messages of one conversation and the field to answer in: the same
 * transcript and composer a channel has, with a history that has a beginning,
 * stated once above the first message rather than assumed.
 *
 * The room shows it, and during the conversation's call so does the column
 * beside the call. It is one piece so the two can never differ.
 */
export function DmChat({
  draftScope,
  restoringFiles,
  peer,
  username,
  sections,
  onSend,
  hasOlderMessages = false,
  loadingOlderMessages = false,
  onLoadOlderMessages,
  chips,
  onAttach,
  onRemoveChip,
  onRetryChip,
  onReorderChips,
  onOpenProfile,
  customEmoji,
  translation,
  attachments,
  introAction,
  introText,
  renderNotice,
  composerBlocked,
  composerBlockedIcon = "lock",
  typing,
  scheduling,
}: DmChatProps) {
  const t = translation?.t ?? translateForDocument;
  const name = peer.displayName;

  const intro = useMemo(
    () => (
      <div className="dm-intro">
        <Avatar
          id={peer.id}
          displayName={name}
          initials={peer.initials}
          avatarUrl={peer.avatarUrl}
          size="xl"
        />
        <h3>{name}</h3>
        <span className="dm-handle">@{username}</span>
        <p>{introText ?? t("dm.intro")}</p>
        {introAction === undefined ? null : <div className="dm-intro-act">{introAction}</div>}
      </div>
    ),
    [peer.id, peer.initials, peer.avatarUrl, name, username, introAction, introText, t],
  );

  return (
    <>
      <Transcript
        sections={sections}
        label={t("dm.messagesWith", { name })}
        onOpenAuthor={onOpenProfile}
        customEmoji={customEmoji}
        translation={translation}
        attachments={attachments}
        intro={intro}
        hasOlder={hasOlderMessages}
        loadingOlder={loadingOlderMessages}
        onLoadOlder={onLoadOlderMessages}
        renderNotice={renderNotice}
      />
      {typing}
      {composerBlocked === undefined ? (
        <Composer
          key={draftScope ?? peer.id}
          draftScope={draftScope}
          restoringFiles={restoringFiles}
          channelName={name}
          placeholder={t("dm.writeTo", { name })}
          chips={chips}
          onSubmit={onSend}
          onAttach={onAttach}
          onRemoveChip={onRemoveChip}
          onRetryChip={onRetryChip}
          onReorderChips={onReorderChips}
          customEmoji={customEmoji}
          {...(scheduling === undefined ? {} : { scheduling })}
          locale={translation?.locale}
          t={t}
        />
      ) : (
        <div className="dm-composer-off" role="note">
          <Icon name={composerBlockedIcon} size={16} />
          <span>{composerBlocked}</span>
        </div>
      )}
    </>
  );
}
