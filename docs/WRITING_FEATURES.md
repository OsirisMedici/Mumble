# English writing and correction features

This change brings the personal-trial dictation features into Mumble. The application keeps Mumble's existing identity, data directory, executable, installer and Windows portable compatibility. Existing installations do not import trial settings, recordings, dictionaries, credentials or models.

## Settings

- **Clean Dictation → English writing profiles** provides opt-in **Grammar only** and **Work message** modes, saved context/examples, and a text preview. With Clean Dictation enabled, an enabled profile also processes regular dictation. Both profiles currently support English only.
- **Clean Dictation → Brand dictionary** provides local, contextual corrections for Blinkit, Amazon, Swiggy, Zomato, Canva and Chalk and Crayon. Ordinary blanket, tomato, canvas, chalk and crayon uses remain protected. Listed names bypass the older context-free fuzzy matcher.
- **Formatting** keeps English spoken numbers and email addresses configurable. Spoken addresses accept attherate, at the rate, at sign, dot, underscore, hyphen and plus. Username digit sequences are preserved. History displays and copies formatted text by default and offers the original transcript separately.
- **Formatting → Learn from my corrections** is an opt-in macOS experiment. After a verified paste, replace a word in the same focused field and pause for 2 seconds. A local dictionary stores the replacement and up to 2 nearby words on each side, then applies it in matching phrases. Review entries and use **Forget** to remove one.

All new profile/dictionary/learning features default off. New installations default to English recognition; existing explicit language choices, including Auto Detect, remain unchanged. Users of other recognition languages should leave the English writing profiles disabled.

Correction learning uses the existing Accessibility permission. It watches only the most recent paste for up to 60 seconds, stops on focus change/new paste/cancellation, and excludes password fields, numbers, addresses, URLs, identifiers, quoted/code text and rewrites. Auto-submit must be off. Some editors do not expose editable text and selection. It saves at most 200 entries in `correction_memory.json`; full field contents are transient. This dictionary does not retrain the speech recognizer. Automatic edit learning is not implemented for Windows.

## Cleanup while recording

With a streaming recognizer, enabled writing profile and a local Custom cleanup endpoint, stable whole drafts are processed during recording. Requests are debounced for 700 ms, start at least 3 seconds apart and run one at a time. There is no total-request cap that would stop preparation midway through a long take. Inputs over 8,000 bytes use the normal final path.

At stop, Mumble reuses a completed or in-flight draft only when the final transcript and settings match exactly. Otherwise it discards the stale draft and performs normal final cleanup. Cancel aborts pending work. No speculative draft is pasted while recording, and no independently rewritten sentence fragments are joined.

Grammar profiles, contextual brand/common-word checks, protected email/negation checks, number formatting and correction-memory application retain the normal final-output order. The scheduler supports only Custom endpoints on localhost, 127.0.0.1 or ::1. It does not add speculative cloud requests or use non-cancellable Apple Intelligence inference. Local model work can contend with recognition for the GPU. A changed final draft can still require the full cleanup wait; no fixed latency is promised.

## Optional local cleanup provider

A running Ollama-compatible endpoint can be selected under Custom. The example [Modelfile](writing/Modelfile) uses Qwen3 4B Instruct, temperature 0, seed 42 and an 8,192-token context. It is a sampling preset, not a fine-tuned model. No model weights or running provider are bundled or automatically installed.

```sh
OLLAMA_HOST=127.0.0.1:11434 OLLAMA_NO_CLOUD=1 OLLAMA_CONTEXT_LENGTH=8192 OLLAMA_KEEP_ALIVE=15m ollama serve
```

From the repository root, in another terminal:

```sh
ollama pull qwen3:4b-instruct
ollama create mumble-writing -f docs/writing/Modelfile
```

Set Custom base URL to `http://127.0.0.1:11434/v1` and model to `mumble-writing`. This local endpoint does not require an API key. Keep the server running. The keep-alive setting above retains its model for 15 minutes after the last request; it does not change system-wide services or the independent recognizer-unload setting. The [starter context](writing/context.txt) is optional.

## Rules and diagnostics

The source files [English rules](writing/ENGLISH_RULES.md), [grammar/punctuation guide](writing/ENGLISH_GRAMMAR_PUNCTUATION.md), [formatter prompt](writing/ENGLISH_FORMATTER_PROMPT.txt) and [punctuation prompt](writing/ENGLISH_PUNCTUATION_PROMPT.txt) document intended behavior. [English examples](writing/ENGLISH_CASES.json) and [brand examples](writing/BRAND_CASES.json) are specifications, not a claim that every case passes a model or microphone test.

The native executable offers:

- `--profile-settings`: text-only profile settings without microphone, tray, recorder, shortcuts or autostart.
- `--preview-dictation "TEXT"`: the normal final-output pipeline without microphone, paste or history.
- `--preview-writing-profile "TEXT"` and `--preview-brand-dictionary "TEXT"`: focused text checks.
- `--preview-live-cleanup "TEXT"`: one stable draft with an 8-second lead, followed by the remaining stop-to-output time. This controlled text check excludes microphone finalization and paste.
- `--export-bindings PATH`: export the native TypeScript API without opening the UI.

## Validation and limits

The trial feature implementation passed 332 native tests and frontend lint, formatting, build, keyboard and settings checks; Clippy completed with existing warnings. Three local-model text comparisons gave identical normal/live output for grammar/negation, brands and ordinary words, and email digits/currency. Their 3–13 ms remaining time after an 8-second stable-draft lead is not microphone-to-paste latency.

Live voice checks were mixed. Brand/common-word preservation and one number/email test passed. Other takes misrecognized clauses, quantities and email usernames; final cleanup sometimes changed requests into third-person descriptions or inferred punctuation in an address. The initial 24-draft scheduler cap was exposed by a long take and replaced with the rolling interval above. Fresh microphone acceptance of that scheduler adjustment remains pending. Text formatting cannot reliably recover facts already misheard by recognition. These checks do not establish complete grammar correctness, unchanged meaning for every paragraph, a guaranteed speed improvement, or Windows microphone/paste acceptance.

The upstream integration passed 331 native tests with Mumble’s original portable compatibility tests, frontend lint/format/build and settings/keyboard checks, and Clippy with existing warnings. This main-app port has not been installed over an existing user app; main-app microphone/paste and Windows acceptance remain separate checks.
