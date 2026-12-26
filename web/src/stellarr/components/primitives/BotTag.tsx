import { useLanguage } from "@/state/LanguageProvider";

/** The label of a bot beside its name, where a person has their presence. */
export function BotTag() {
  const { t } = useLanguage();
  return <span className="bot-tag">{t("integration.tag.bot")}</span>;
}
