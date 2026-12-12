import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Pencil, Plus, Sparkles, Trash2 } from "lucide-react";
import { commands, type BrandEntry } from "@/bindings";
import { useSettings } from "../../../hooks/useSettings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { Button } from "../../ui/Button";

interface RuleDraft {
  id: string;
  brand: string;
  aliases: string;
  contextWords: string;
  excludeWords: string;
}

const EMPTY_DRAFT: RuleDraft = {
  id: "",
  brand: "",
  aliases: "",
  contextWords: "",
  excludeWords: "",
};

const STARTER_RULES: BrandEntry[] = [
  {
    id: "canva",
    brand: "Canva",
    aliases: ["carva", "canvas"],
    context_words: ["instagram", "poster", "design", "template"],
    exclude_words: ["paint", "painting", "brush", "resize", "html", "class"],
  },
  {
    id: "blinkit",
    brand: "Blinkit",
    aliases: ["blink it", "blinket", "plinkit", "blanket"],
    context_words: ["groceries", "grocery", "milk", "vegetables"],
    exclude_words: ["soft", "warm", "bed"],
  },
  {
    id: "zomato",
    brand: "Zomato",
    aliases: ["somato", "sumato", "tomato"],
    context_words: ["dinner", "lunch", "food", "breakfast"],
    exclude_words: ["soup", "sauce", "salad", "juice"],
  },
];

function parseTerms(input: string): string[] {
  return input
    .split(",")
    .map((part) => part.trim())
    .filter(Boolean);
}

function entryToDraft(entry: BrandEntry): RuleDraft {
  return {
    id: entry.id,
    brand: entry.brand,
    aliases: entry.aliases.join(", "),
    contextWords: entry.context_words.join(", "),
    excludeWords: entry.exclude_words.join(", "),
  };
}

export const BrandDictionarySettings = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating, refreshSettings } =
    useSettings();
  const enabled = getSetting("brand_dictionary_enabled") ?? false;
  const entries = getSetting("brand_dictionary_entries") ?? [];

  const [draft, setDraft] = useState<RuleDraft>(EMPTY_DRAFT);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [savingEntries, setSavingEntries] = useState(false);

  const [text, setText] = useState(() => t("settings.brandDictionary.sample"));
  const [output, setOutput] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [previewError, setPreviewError] = useState(false);

  const generation = useRef(0);
  const active = useRef(true);
  const brandInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    generation.current += 1;
    setOutput(null);
    setPreviewError(false);
  }, [text, enabled, entries]);

  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
      generation.current += 1;
    };
  }, []);

  const persistEntries = async (nextEntries: BrandEntry[]) => {
    setSavingEntries(true);
    setFormError(null);
    generation.current += 1;
    setOutput(null);
    try {
      const result = await commands.setBrandDictionaryEntries(nextEntries);
      if (result.status === "error") {
        if (active.current) setFormError(result.error);
        return false;
      }
      if (!(await refreshSettings())) {
        if (active.current) setFormError(t("settings.brandDictionary.error"));
        return false;
      }
      return true;
    } catch {
      if (active.current) setFormError(t("settings.brandDictionary.error"));
      return false;
    } finally {
      if (active.current) setSavingEntries(false);
    }
  };

  const handleSaveRule = async () => {
    const brand = draft.brand.trim();
    if (!brand) {
      setFormError(t("settings.brandDictionary.brandRequired"));
      return;
    }
    const nextEntry: BrandEntry = {
      id: editingId ?? `brand-${Date.now()}`,
      brand,
      aliases: parseTerms(draft.aliases),
      context_words: parseTerms(draft.contextWords),
      exclude_words: parseTerms(draft.excludeWords),
    };
    const nextEntries = editingId
      ? entries.map((entry) => (entry.id === editingId ? nextEntry : entry))
      : [nextEntry, ...entries];
    if (await persistEntries(nextEntries)) {
      setDraft(EMPTY_DRAFT);
      setEditingId(null);
    }
  };

  const handleEdit = (entry: BrandEntry) => {
    setDraft(entryToDraft(entry));
    setEditingId(entry.id);
    setFormError(null);
    brandInputRef.current?.focus();
  };

  const handleCancelEdit = () => {
    setDraft(EMPTY_DRAFT);
    setEditingId(null);
    setFormError(null);
  };

  const handleDelete = async (id: string) => {
    const nextEntries = entries.filter((entry) => entry.id !== id);
    if (await persistEntries(nextEntries)) {
      if (editingId === id) {
        setDraft(EMPTY_DRAFT);
        setEditingId(null);
      }
    }
  };

  const handleLoadSamples = async () => {
    await persistEntries(STARTER_RULES);
  };

  const preview = async () => {
    const request = ++generation.current;
    setRunning(true);
    setPreviewError(false);
    setOutput(null);
    try {
      const result = await commands.previewBrandDictionary(text);
      if (active.current && generation.current === request) {
        if (result.status === "ok") setOutput(result.data);
        else setPreviewError(true);
      }
    } catch {
      if (active.current && generation.current === request) {
        setPreviewError(true);
      }
    } finally {
      if (active.current) setRunning(false);
    }
  };

  const inputClass =
    "w-full rounded-md border border-mid-gray/30 bg-background px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-logo-primary";
  const toggleBusy = isUpdating("brand_dictionary_enabled");

  return (
    <SettingsGroup
      title={t("settings.brandDictionary.title")}
      description={t("settings.brandDictionary.description")}
    >
      <ToggleSwitch
        checked={enabled}
        onChange={(value) =>
          void updateSetting("brand_dictionary_enabled", value)
        }
        label={t("settings.brandDictionary.enable")}
        description={t("settings.brandDictionary.scope")}
        descriptionMode="inline"
        grouped
        disabled={toggleBusy || savingEntries || running}
        isUpdating={toggleBusy}
      />

      <div className="p-4 space-y-5">
        <div className="space-y-3 rounded-md border border-mid-gray/25 p-3.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="text-sm font-medium">
              {t(
                editingId
                  ? "settings.brandDictionary.editRuleTitle"
                  : "settings.brandDictionary.addRuleTitle",
              )}
            </p>
            <span className="text-xs text-mid-gray">
              {t("settings.brandDictionary.count", {
                count: entries.length,
                max: 200,
              })}
            </span>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div className="space-y-1.5">
              <label
                htmlFor="brand-rule-name"
                className="block text-xs font-medium text-mid-gray"
              >
                {t("settings.brandDictionary.brandLabel")}
              </label>
              <input
                ref={brandInputRef}
                id="brand-rule-name"
                type="text"
                value={draft.brand}
                maxLength={80}
                disabled={savingEntries}
                placeholder={t("settings.brandDictionary.brandPlaceholder")}
                onChange={(event) => {
                  setDraft((prev) => ({ ...prev, brand: event.target.value }));
                  if (formError) setFormError(null);
                }}
                className={inputClass}
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="brand-rule-aliases"
                className="block text-xs font-medium text-mid-gray"
              >
                {t("settings.brandDictionary.aliasesLabel")}
              </label>
              <input
                id="brand-rule-aliases"
                type="text"
                value={draft.aliases}
                disabled={savingEntries}
                placeholder={t("settings.brandDictionary.aliasesPlaceholder")}
                onChange={(event) =>
                  setDraft((prev) => ({ ...prev, aliases: event.target.value }))
                }
                className={inputClass}
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="brand-rule-context"
                className="block text-xs font-medium text-mid-gray"
              >
                {t("settings.brandDictionary.contextLabel")}
              </label>
              <input
                id="brand-rule-context"
                type="text"
                value={draft.contextWords}
                disabled={savingEntries}
                placeholder={t("settings.brandDictionary.contextPlaceholder")}
                onChange={(event) =>
                  setDraft((prev) => ({
                    ...prev,
                    contextWords: event.target.value,
                  }))
                }
                className={inputClass}
              />
            </div>

            <div className="space-y-1.5">
              <label
                htmlFor="brand-rule-exclude"
                className="block text-xs font-medium text-mid-gray"
              >
                {t("settings.brandDictionary.excludeLabel")}
              </label>
              <input
                id="brand-rule-exclude"
                type="text"
                value={draft.excludeWords}
                disabled={savingEntries}
                placeholder={t("settings.brandDictionary.excludePlaceholder")}
                onChange={(event) =>
                  setDraft((prev) => ({
                    ...prev,
                    excludeWords: event.target.value,
                  }))
                }
                className={inputClass}
              />
            </div>
          </div>

          <p className="text-xs text-mid-gray">
            {t("settings.brandDictionary.ruleHint")}
          </p>

          {formError ? (
            <p role="alert" className="text-xs text-red-400">
              {formError}
            </p>
          ) : null}

          <div className="flex flex-wrap items-center gap-2">
            <Button
              onClick={() => void handleSaveRule()}
              disabled={savingEntries || !draft.brand.trim()}
            >
              <span className="inline-flex items-center gap-1.5">
                <Plus className="w-3.5 h-3.5" aria-hidden="true" />
                {t(
                  editingId
                    ? "settings.brandDictionary.saveRule"
                    : "settings.brandDictionary.addRule",
                )}
              </span>
            </Button>
            {editingId ? (
              <Button
                variant="secondary"
                onClick={handleCancelEdit}
                disabled={savingEntries}
              >
                {t("settings.brandDictionary.cancelEdit")}
              </Button>
            ) : null}
            {entries.length === 0 ? (
              <Button
                variant="secondary"
                onClick={() => void handleLoadSamples()}
                disabled={savingEntries}
              >
                <span className="inline-flex items-center gap-1.5">
                  <Sparkles className="w-3.5 h-3.5" aria-hidden="true" />
                  {t("settings.brandDictionary.loadSamples")}
                </span>
              </Button>
            ) : null}
          </div>
        </div>

        {entries.length === 0 ? (
          <p className="text-sm text-mid-gray">
            {t("settings.brandDictionary.empty")}
          </p>
        ) : (
          <ul className="space-y-2">
            {entries.map((entry) => (
              <li
                key={entry.id}
                className={`flex flex-wrap items-start justify-between gap-3 rounded-md border p-3 ${
                  editingId === entry.id
                    ? "border-logo-primary/60 bg-mid-gray/5"
                    : "border-mid-gray/20"
                }`}
              >
                <div className="min-w-0 flex-1 space-y-1.5">
                  <p className="text-sm font-medium break-words">
                    {entry.brand}
                  </p>
                  <div className="flex flex-wrap gap-1.5 text-xs text-mid-gray">
                    {entry.aliases.length > 0 ? (
                      <span className="rounded bg-mid-gray/10 px-2 py-0.5 break-words">
                        {t("settings.brandDictionary.heardAsBadge", {
                          items: entry.aliases.join(", "),
                        })}
                      </span>
                    ) : null}
                    {entry.context_words.length > 0 ? (
                      <span className="rounded bg-mid-gray/10 px-2 py-0.5 break-words">
                        {t("settings.brandDictionary.contextBadge", {
                          items: entry.context_words.join(", "),
                        })}
                      </span>
                    ) : null}
                    {entry.exclude_words.length > 0 ? (
                      <span className="rounded bg-mid-gray/10 px-2 py-0.5 break-words">
                        {t("settings.brandDictionary.excludeBadge", {
                          items: entry.exclude_words.join(", "),
                        })}
                      </span>
                    ) : null}
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => handleEdit(entry)}
                    disabled={savingEntries}
                    aria-label={t("settings.brandDictionary.editAria", {
                      brand: entry.brand,
                    })}
                    className="inline-flex items-center gap-1 rounded-md border border-mid-gray/30 px-2.5 py-1.5 text-xs hover:bg-mid-gray/10 disabled:opacity-50"
                  >
                    <Pencil className="w-3.5 h-3.5" aria-hidden="true" />
                    {t("settings.brandDictionary.edit")}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleDelete(entry.id)}
                    disabled={savingEntries}
                    aria-label={t("settings.brandDictionary.deleteAria", {
                      brand: entry.brand,
                    })}
                    className="inline-flex items-center gap-1 rounded-md border border-mid-gray/30 px-2.5 py-1.5 text-xs hover:bg-mid-gray/10 disabled:opacity-50"
                  >
                    <Trash2 className="w-3.5 h-3.5" aria-hidden="true" />
                    {t("settings.brandDictionary.delete")}
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}

        <div className="border-t border-mid-gray/20 pt-4 space-y-3">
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
            className={inputClass}
          />
          <p className="text-xs text-mid-gray">
            {t("settings.brandDictionary.notice")}
          </p>
          <Button
            onClick={() => void preview()}
            disabled={
              !enabled ||
              entries.length === 0 ||
              !text.trim() ||
              savingEntries ||
              running
            }
          >
            {t(
              running
                ? "settings.brandDictionary.running"
                : "settings.brandDictionary.preview",
            )}
          </Button>
          {previewError ? (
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
      </div>
    </SettingsGroup>
  );
};
