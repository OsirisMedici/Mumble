import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { commands, type CorrectionMemory } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { ToggleSwitch } from "@/components/ui/ToggleSwitch";

export const CorrectionMemorySettings = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const enabled = getSetting("correction_learning_enabled") ?? false;
  const [memory, setMemory] = useState<CorrectionMemory | null>(null);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [practice, setPractice] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const reload = useCallback(async () => {
    try {
      setMemory(await commands.getCorrectionMemory());
      setFailed(false);
    } catch {
      setFailed(true);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    void reload();
    const subscription = listen("correction-memory-changed", () => {
      if (!cancelled) void reload();
    });
    return () => {
      cancelled = true;
      void subscription.then((unlisten) => unlisten());
    };
  }, [reload]);

  const insertPractice = async () => {
    field.current?.focus();
    field.current?.select();
    setBusy(true);
    try {
      const result = await commands.practiceCorrectionLearning();
      setFailed(result.status === "error");
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };

  const remove = async (id: string) => {
    setBusy(true);
    try {
      const result = await commands.removeLearnedCorrection(id);
      if (result.status === "error") setFailed(true);
      else await reload();
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <SettingsGroup title={t("settings.formatting.memory.title")}>
      <ToggleSwitch
        checked={enabled}
        onChange={(value) =>
          updateSetting("correction_learning_enabled", value)
        }
        isUpdating={isUpdating("correction_learning_enabled")}
        disabled={!memory?.supported}
        label={t("settings.formatting.memory.toggle")}
        description={t("settings.formatting.memory.description")}
        descriptionMode="inline"
        grouped
      />
      <div className="p-4 space-y-4 text-sm">
        <p className="text-mid-gray">
          {t("settings.formatting.memory.privacy")}
        </p>
        {memory && !memory.supported && (
          <p>{t("settings.formatting.memory.unsupported")}</p>
        )}
        {enabled && memory?.supported && (
          <>
            <p role="status" aria-live="polite">
              {t(
                `settings.formatting.memory.status.${memory.status || "idle"}`,
              )}
            </p>
            <div className="space-y-2 rounded-md border border-mid-gray/30 p-3">
              <p className="font-medium">
                {t("settings.formatting.memory.practiceTitle")}
              </p>
              <p className="text-mid-gray">
                {t("settings.formatting.memory.practiceHint")}
              </p>
              <label htmlFor="correction-practice" className="block">
                {t("settings.formatting.memory.practiceLabel")}
              </label>
              <textarea
                ref={field}
                id="correction-practice"
                value={practice}
                onChange={(event) => setPractice(event.target.value)}
                maxLength={2000}
                rows={2}
                className="w-full rounded-md border border-mid-gray/30 bg-background px-3 py-2 focus:outline-none focus:ring-2 focus:ring-logo-primary"
              />
              <button
                type="button"
                disabled={busy || getSetting("auto_submit")}
                onClick={() => void insertPractice()}
                className="rounded-md border border-mid-gray/30 px-3 py-2 hover:bg-mid-gray/10 disabled:opacity-50"
              >
                {t("settings.formatting.memory.practiceButton")}
              </button>
            </div>
          </>
        )}
        {failed && <p role="alert">{t("settings.formatting.memory.error")}</p>}
        <p className="font-medium">
          {t("settings.formatting.memory.saved", {
            count: memory?.entries.length ?? 0,
          })}
        </p>
        {memory?.entries.length === 0 && (
          <p className="text-mid-gray">
            {t("settings.formatting.memory.empty")}
          </p>
        )}
        <ul className="space-y-2">
          {memory?.entries.map((entry) => (
            <li
              key={entry.id}
              className="flex items-center justify-between gap-3 rounded-md border border-mid-gray/20 p-3"
            >
              <div className="min-w-0 break-words">
                <p className="font-medium">
                  {t("settings.formatting.memory.replacement", {
                    heard: entry.heard,
                    corrected: entry.corrected,
                  })}
                </p>
                <p className="text-mid-gray">
                  {[...entry.before, entry.heard, ...entry.after].join(" ")}
                </p>
              </div>
              <button
                type="button"
                onClick={() => void remove(entry.id)}
                disabled={busy}
                aria-label={t("settings.formatting.memory.forgetLabel", {
                  heard: entry.heard,
                  corrected: entry.corrected,
                })}
                className="shrink-0 rounded-md border border-mid-gray/30 px-3 py-2 hover:bg-mid-gray/10 disabled:opacity-50"
              >
                {t("settings.formatting.memory.forget")}
              </button>
            </li>
          ))}
        </ul>
      </div>
    </SettingsGroup>
  );
};
