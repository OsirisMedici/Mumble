import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { useSettings } from "../../../hooks/useSettings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { Button } from "../../ui/Button";

export const BrandDictionarySettings = () => {
  const { t } = useTranslation();
  const { getSetting, refreshSettings } = useSettings();
  const enabled = getSetting("brand_dictionary_enabled") ?? false;
  const [text, setText] = useState(() => t("settings.brandDictionary.sample"));
  const [output, setOutput] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState(false);
  const generation = useRef(0);
  const active = useRef(true);

  useEffect(() => {
    generation.current += 1;
    setOutput(null);
    setError(false);
  }, [text, enabled]);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
      generation.current += 1;
    };
  }, []);

  const save = async (value: boolean) => {
    setSaving(true);
    setError(false);
    generation.current += 1;
    setOutput(null);
    try {
      await commands.setBrandDictionaryEnabled(value);
      if (!(await refreshSettings())) throw new Error("refresh");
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
    setOutput(null);
    try {
      const result = await commands.previewBrandDictionary(text);
      if (active.current && generation.current === request) {
        if (result.status === "ok") setOutput(result.data);
        else setError(true);
      }
    } catch {
      if (active.current && generation.current === request) setError(true);
    } finally {
      if (active.current) setRunning(false);
    }
  };

  return (
    <SettingsGroup
      title={t("settings.brandDictionary.title")}
      description={t("settings.brandDictionary.description")}
    >
      <ToggleSwitch
        checked={enabled}
        onChange={(value) => void save(value)}
        label={t("settings.brandDictionary.enable")}
        description={t("settings.brandDictionary.scope")}
        descriptionMode="inline"
        grouped
        disabled={saving || running}
        isUpdating={saving}
      />
      <div className="p-4 space-y-3">
        <p className="text-sm">{t("settings.brandDictionary.brands")}</p>
        <details className="text-sm">
          <summary className="cursor-pointer font-medium">
            {t("settings.brandDictionary.rules")}
          </summary>
          <ul className="list-disc ps-5 mt-2 space-y-2 text-mid-gray">
            {["blinkit", "zomato", "canva", "tools", "other", "literal"].map(
              (rule) => (
                <li key={rule}>{t(`settings.brandDictionary.${rule}`)}</li>
              ),
            )}
          </ul>
        </details>
        <label
          htmlFor="brand-dictionary-preview"
          className="block text-sm font-medium"
        >
          {t("settings.brandDictionary.input")}
        </label>
        <textarea
          id="brand-dictionary-preview"
          value={text}
          onChange={(event) => setText(event.target.value)}
          rows={3}
          maxLength={2000}
          className="w-full rounded-md border border-mid-gray/30 bg-background px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-logo-primary"
        />
        <p className="text-xs text-mid-gray">
          {t("settings.brandDictionary.notice")}
        </p>
        <Button
          onClick={() => void preview()}
          disabled={!enabled || !text.trim() || saving || running}
        >
          {t(
            running
              ? "settings.brandDictionary.running"
              : "settings.brandDictionary.preview",
          )}
        </Button>
        {error ? (
          <p role="alert" className="text-sm text-red-400">
            {t("settings.brandDictionary.error")}
          </p>
        ) : null}
        {output !== null ? (
          <div className="space-y-2">
            <p className="text-sm font-medium">
              {t("settings.brandDictionary.output")}
            </p>
            <output
              aria-live="polite"
              className="block whitespace-pre-wrap break-words rounded-md bg-mid-gray/10 p-3 text-sm select-text"
            >
              {output}
            </output>
          </div>
        ) : null}
      </div>
    </SettingsGroup>
  );
};
