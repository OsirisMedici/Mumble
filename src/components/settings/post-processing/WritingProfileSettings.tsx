import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type WritingProfile, type WritingPreview } from "@/bindings";
import { useSettings } from "../../../hooks/useSettings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { Button } from "../../ui/Button";

const EMPTY: WritingProfile = {
  enabled: false,
  mode: "grammar_only",
  context: "",
  examples: "",
};

export const WritingProfileSettings = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const saved = getSetting("writing_profile") ?? EMPTY;
  const cleanupEnabled = getSetting("post_process_enabled") ?? false;
  const provider = getSetting("post_process_provider_id");
  const models = getSetting("post_process_models");
  const baseUrls = getSetting("post_process_providers");
  const [draft, setDraft] = useState<WritingProfile>(saved);
  const [text, setText] = useState(() =>
    t("settings.writingProfile.exampleText"),
  );
  const [result, setResult] = useState<WritingPreview | null>(null);
  const [saving, setSaving] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState(false);
  const generation = useRef(0);
  const active = useRef(true);
  const toggleBusy = isUpdating("writing_profile");

  const dirty =
    draft.mode !== saved.mode ||
    draft.context !== saved.context ||
    draft.examples !== saved.examples;

  useEffect(() => {
    setDraft({
      enabled: saved.enabled,
      mode: saved.mode,
      context: saved.context,
      examples: saved.examples,
    });
  }, [saved.enabled, saved.mode, saved.context, saved.examples]);

  useEffect(() => {
    generation.current += 1;
    setResult(null);
    setError(false);
  }, [
    text,
    saved.enabled,
    draft.mode,
    draft.context,
    draft.examples,
    cleanupEnabled,
    provider,
    models,
    baseUrls,
  ]);

  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
      generation.current += 1;
    };
  }, []);

  const toggleEnabled = async (enabled: boolean) => {
    setError(false);
    const nextProfile: WritingProfile = {
      ...saved,
      enabled,
    };
    setDraft((value) => ({ ...value, enabled }));
    try {
      await updateSetting("writing_profile", nextProfile);
    } catch {
      if (active.current) setError(true);
    }
  };

  const save = async () => {
    setSaving(true);
    setError(false);
    try {
      await updateSetting("writing_profile", {
        ...draft,
        enabled: saved.enabled,
      });
    } catch {
      if (active.current) setError(true);
    } finally {
      if (active.current) setSaving(false);
    }
  };

  const preview = async () => {
    const request = ++generation.current;
    setRunning(true);
    setError(false);
    setResult(null);
    try {
      const response = await commands.previewWritingProfile(text);
      if (active.current && request === generation.current) {
        if (response.status === "ok") setResult(response.data);
        else setError(true);
      }
    } catch {
      if (active.current && request === generation.current) setError(true);
    } finally {
      if (active.current) setRunning(false);
    }
  };

  const textClass =
    "w-full rounded-md border border-mid-gray/30 bg-background px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-logo-primary";
  return (
    <SettingsGroup
      title={t("settings.writingProfile.title")}
      description={t("settings.writingProfile.description")}
    >
      <ToggleSwitch
        checked={saved.enabled}
        onChange={(enabled) => void toggleEnabled(enabled)}
        label={t("settings.writingProfile.enable")}
        description={t("settings.writingProfile.enableDescription")}
        descriptionMode="inline"
        grouped
        disabled={saving || toggleBusy}
        isUpdating={toggleBusy}
      />
      <div className="p-4 space-y-4">
        {saved.enabled && !cleanupEnabled ? (
          <p role="status" className="text-xs text-mid-gray">
            {t("settings.writingProfile.needsCleanup")}
          </p>
        ) : null}
        <div className="space-y-2">
          <label
            htmlFor="writing-profile-mode"
            className="block text-sm font-medium"
          >
            {t("settings.writingProfile.mode")}
          </label>
          <select
            id="writing-profile-mode"
            value={draft.mode}
            disabled={saving}
            onChange={(event) =>
              setDraft((value) => ({
                ...value,
                mode: event.target.value as WritingProfile["mode"],
              }))
            }
            className={textClass}
          >
            <option value="grammar_only">
              {t("settings.writingProfile.grammarOnly")}
            </option>
            <option value="work_message">
              {t("settings.writingProfile.workMessage")}
            </option>
          </select>
          <p className="text-xs text-mid-gray">
            {t(
              `settings.writingProfile.${draft.mode === "grammar_only" ? "grammarDescription" : "workDescription"}`,
            )}
          </p>
        </div>
        <div className="space-y-2">
          <label
            htmlFor="writing-profile-context"
            className="block text-sm font-medium"
          >
            {t("settings.writingProfile.context")}
          </label>
          <textarea
            id="writing-profile-context"
            value={draft.context}
            maxLength={4000}
            rows={3}
            disabled={saving}
            onChange={(event) =>
              setDraft((value) => ({ ...value, context: event.target.value }))
            }
            placeholder={t("settings.writingProfile.contextPlaceholder")}
            className={textClass}
          />
        </div>
        <div className="space-y-2">
          <label
            htmlFor="writing-profile-examples"
            className="block text-sm font-medium"
          >
            {t("settings.writingProfile.examples")}
          </label>
          <textarea
            id="writing-profile-examples"
            value={draft.examples}
            maxLength={4000}
            rows={3}
            disabled={saving}
            onChange={(event) =>
              setDraft((value) => ({ ...value, examples: event.target.value }))
            }
            placeholder={t("settings.writingProfile.examplesPlaceholder")}
            className={textClass}
          />
        </div>
        <p className="text-xs text-mid-gray">
          {t("settings.writingProfile.privacy")}
        </p>
        <div className="flex flex-wrap items-center gap-3">
          <Button
            onClick={() => void save()}
            disabled={!dirty || saving || running}
          >
            {t(
              saving
                ? "settings.writingProfile.saving"
                : "settings.writingProfile.save",
            )}
          </Button>
          {dirty ? (
            <p className="text-xs text-mid-gray">
              {t("settings.writingProfile.unsaved")}
            </p>
          ) : null}
        </div>
        <div className="border-t border-mid-gray/20 pt-4 space-y-3">
          <label
            htmlFor="writing-profile-preview"
            className="block text-sm font-medium"
          >
            {t("settings.writingProfile.previewInput")}
          </label>
          <textarea
            id="writing-profile-preview"
            value={text}
            maxLength={2000}
            rows={3}
            onChange={(event) => setText(event.target.value)}
            className={textClass}
          />
          <p className="text-xs text-mid-gray">
            {t("settings.writingProfile.previewNotice")}
          </p>
          <Button
            onClick={() => void preview()}
            disabled={
              running ||
              saving ||
              dirty ||
              !saved.enabled ||
              !cleanupEnabled ||
              !text.trim()
            }
          >
            {t(
              running
                ? "settings.writingProfile.running"
                : "settings.writingProfile.preview",
            )}
          </Button>
          {!cleanupEnabled ? (
            <p className="text-xs text-mid-gray">
              {t("settings.writingProfile.needsCleanup")}
            </p>
          ) : null}
          {error ? (
            <p role="alert" className="text-sm text-red-400">
              {t("settings.writingProfile.error")}
            </p>
          ) : null}
          {result ? (
            <div className="space-y-2">
              <p className="text-sm font-medium">
                {t(
                  result.applied
                    ? "settings.writingProfile.output"
                    : "settings.writingProfile.fallback",
                )}
              </p>
              <output
                aria-live="polite"
                className="block whitespace-pre-wrap break-words rounded-md bg-mid-gray/10 p-3 text-sm select-text"
              >
                {result.output}
              </output>
              {!result.applied ? (
                <p className="text-xs text-mid-gray">
                  {t("settings.writingProfile.fallbackHelp")}
                </p>
              ) : null}
            </div>
          ) : null}
        </div>
      </div>
    </SettingsGroup>
  );
};
